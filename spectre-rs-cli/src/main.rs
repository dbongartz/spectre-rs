use std::error::Error;
use std::fs::File;
use std::io::{self, IsTerminal, Read, Write};
use std::num::NonZeroU32;
use std::process::ExitCode;

use clap::{
    Parser,
    builder::{PossibleValue, PossibleValuesParser, Styles, TypedValueParser, styling::AnsiColor},
};
use colored::Colorize;
use rustyline::{Behavior, Config, DefaultEditor, error::ReadlineError};
use secstr::SecStr;
use spectre_rs_core::{
    Purpose, ResultType, UserKey,
    identicon::{Identicon, IdenticonColor},
};
use zeroize::Zeroizing;

/// Longest secret accepted on stdin. A fixed limit lets it be read into one buffer that is wiped
/// afterwards, instead of a growing one that leaves copies behind.
const MAX_STDIN_SECRET: usize = 4096;

#[derive(Debug, Parser)]
#[clap(version, about, author, long_about = None, styles = CLAP_STYLE)]
struct Args {
    /// The user name to use.
    #[clap(short = 'u', long, env = "SPECTRE_USERNAME")]
    user_name: Option<String>,

    /// Supply the secret as a command-line argument. INSECURE: visible in process listings/history.
    #[clap(
        short = 'S',
        long,
        long_help = "Supply the secret as a command-line argument. This is insecure because arguments may be visible in process listings or shell history. Prefer the hidden prompt for interactive use or --secret-stdin for scripts."
    )]
    secret: Option<SecStr>,

    /// Read one secret line from stdin (for scripts; avoids exposing it in argv).
    #[clap(long, conflicts_with = "secret")]
    secret_stdin: bool,

    /// The type of result to generate [default: long for auth, name for ident, phrase for rec].
    #[clap(short = 't', long, value_parser = result_type_parser())]
    pw_type: Option<ResultType>,

    /// The counter: raise it when a site needs a new password.
    #[clap(short = 'c', long, default_value_t = NonZeroU32::MIN)]
    counter: NonZeroU32,

    /// What the result is for.
    #[clap(short = 'p', long, value_parser = purpose_parser(), default_value = "auth")]
    purpose: Purpose,

    /// The site name to use.
    site_name: Option<String>,
}

/// Exit status after Ctrl-C at a prompt, as if the shell had seen the interrupt itself.
const EXIT_INTERRUPTED: u8 = 130;

/// The user cancelled a prompt: Ctrl-C, or Ctrl-D before any input.
#[derive(Debug)]
enum Cancelled {
    Interrupted,
    EndOfInput,
}

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Interrupted => f.write_str("interrupted"),
            Self::EndOfInput => f.write_str("no input"),
        }
    }
}

impl Error for Cancelled {}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => match error.downcast_ref::<Cancelled>() {
            // The prompt already ended its line; there is nothing more to say.
            Some(Cancelled::Interrupted) => ExitCode::from(EXIT_INTERRUPTED),
            Some(Cancelled::EndOfInput) | None => {
                eprintln!("Error: {error}");
                ExitCode::FAILURE
            }
        },
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let args = Args::parse();

    // Prompting would read the names from the same terminal a script runs in, or hang it.
    if args.secret_stdin && (args.user_name.is_none() || args.site_name.is_none()) {
        return Err("--secret-stdin needs the user name and site name as arguments".into());
    }

    let user_name = read_name(args.user_name, "Enter user name: ", "User")?;
    let site_name = read_name(args.site_name, "Enter site name: ", "Site")?;
    let user_secret = match args.secret {
        Some(secret) => secret,
        None if args.secret_stdin => read_secret_stdin()?,
        None => prompt_secret()?,
    };
    if user_secret.unsecure().is_empty() {
        return Err("secret cannot be empty".into());
    }

    let result = UserKey::derive(&user_name, &user_secret)?
        .site_key(&site_name, args.purpose, args.counter)?
        .result(args.pw_type.unwrap_or(args.purpose.default_type()));
    print_result(result.unsecure(), &Identicon::new(&user_name, &user_secret))?;
    Ok(())
}

/// Returns the name as given, without trimming: whitespace is part of the name, as in every
/// other Spectre client, so trimming it would derive different passwords.
fn read_name(
    provided_name: Option<String>,
    prompt: &str,
    name_kind: &str,
) -> Result<String, Box<dyn Error>> {
    let name = match provided_name {
        Some(name) => name,
        None => prompt_line(prompt)?,
    };
    if name.trim().is_empty() {
        return Err(format!("{name_kind} name cannot be empty").into());
    }
    Ok(name)
}

/// Writes the result and nothing else to a pipe or file; a terminal also gets the identicon.
fn print_result(result: &str, identicon: &Identicon) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    let line = if stdout.is_terminal() {
        let icon = identicon.to_string().color(terminal_color(identicon.color));
        Zeroizing::new(format!("[ {icon} ]: {result}\n"))
    } else {
        Zeroizing::new(format!("{result}\n"))
    };
    // One write of a whole line goes straight out, without a copy staying in stdout's buffer.
    stdout.write_all(line.as_bytes())?;
    stdout.flush()
}

const fn terminal_color(color: IdenticonColor) -> colored::Color {
    match color {
        IdenticonColor::Red => colored::Color::Red,
        IdenticonColor::Green => colored::Color::Green,
        IdenticonColor::Yellow => colored::Color::Yellow,
        IdenticonColor::Blue => colored::Color::Blue,
        IdenticonColor::Magenta => colored::Color::Magenta,
        IdenticonColor::Cyan => colored::Color::Cyan,
        IdenticonColor::White => colored::Color::White,
    }
}

/// Prompts on the terminal itself, so a redirected stdout receives only the result.
fn prompt_line(prompt: &str) -> Result<String, Box<dyn Error>> {
    let config = Config::builder().behavior(Behavior::PreferTerm).build();
    match DefaultEditor::with_config(config)?.readline(prompt) {
        Ok(input) => Ok(input),
        Err(ReadlineError::Interrupted) => Err(Cancelled::Interrupted.into()),
        Err(ReadlineError::Eof) => Err(Cancelled::EndOfInput.into()),
        Err(error) => Err(error.into()),
    }
}

fn prompt_secret() -> Result<SecStr, Box<dyn Error>> {
    let config = rpassword::ConfigBuilder::new()
        .password_feedback_mask('*')
        .build();

    match rpassword::prompt_password_with_config("Enter secret: ", config) {
        Ok(secret) => Ok(SecStr::from(secret)),
        Err(error) => match error.kind() {
            io::ErrorKind::Interrupted => Err(Cancelled::Interrupted.into()),
            io::ErrorKind::UnexpectedEof => Err(Cancelled::EndOfInput.into()),
            _ => Err(error.into()),
        },
    }
}

/// Reads the first line of stdin, without its line ending.
fn read_secret_stdin() -> Result<SecStr, Box<dyn Error>> {
    // Not through `io::stdin()`, whose buffer would keep an unwiped copy.
    let line = read_line(&mut unbuffered_stdin()?)?;
    let line = line.strip_suffix(b"\r").unwrap_or(&line);
    std::str::from_utf8(line).map_err(|_| "the secret on stdin is not valid UTF-8")?;
    Ok(SecStr::from(line))
}

fn read_line(input: &mut impl Read) -> Result<Zeroizing<Vec<u8>>, Box<dyn Error>> {
    let mut line = Zeroizing::new(Vec::with_capacity(MAX_STDIN_SECRET));
    let mut byte = Zeroizing::new([0u8]);
    loop {
        match input.read(&mut *byte) {
            Ok(0) if line.is_empty() => return Err("no secret line was provided on stdin".into()),
            Ok(0) => return Ok(line),
            Ok(_) if byte[0] == b'\n' => return Ok(line),
            Ok(_) if line.len() == MAX_STDIN_SECRET => {
                return Err(format!("the secret is longer than {MAX_STDIN_SECRET} bytes").into());
            }
            Ok(_) => line.push(byte[0]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
}

#[cfg(unix)]
fn unbuffered_stdin() -> io::Result<File> {
    use std::os::fd::AsFd;
    Ok(File::from(io::stdin().as_fd().try_clone_to_owned()?))
}

#[cfg(windows)]
fn unbuffered_stdin() -> io::Result<File> {
    use std::os::windows::io::AsHandle;
    Ok(File::from(io::stdin().as_handle().try_clone_to_owned()?))
}

/// Accepts the core's type names, and the one-letter forms of the original client.
fn result_type_parser() -> impl TypedValueParser<Value = ResultType> {
    PossibleValuesParser::new(ResultType::ALL.map(|kind| {
        PossibleValue::new(kind.name())
            .help(format!(
                "{} characters, {}",
                kind.length(),
                kind.characters()
            ))
            .alias(type_alias(kind))
    }))
    .map(|value| {
        ResultType::ALL
            .into_iter()
            .find(|kind| kind.name() == value || type_alias(*kind) == value)
            .expect("the parser only lets known types through")
    })
}

fn purpose_parser() -> impl TypedValueParser<Value = Purpose> {
    PossibleValuesParser::new([
        PossibleValue::new("auth").alias("a").help("A password"),
        PossibleValue::new("ident").alias("i").help("A login name"),
        PossibleValue::new("rec")
            .alias("r")
            .help("The answer to a security question"),
    ])
    .map(|value| match value.as_str() {
        "auth" | "a" => Purpose::Authentication,
        "ident" | "i" => Purpose::Identification,
        _ => Purpose::Recovery,
    })
}

const fn type_alias(kind: ResultType) -> &'static str {
    match kind {
        ResultType::Maximum => "x",
        ResultType::Long => "l",
        ResultType::Medium => "m",
        ResultType::Basic => "b",
        ResultType::Short => "s",
        ResultType::Pin => "i",
        ResultType::Name => "n",
        ResultType::Phrase => "p",
    }
}

const CLAP_STYLE: Styles = Styles::styled()
    .header(AnsiColor::Yellow.on_default())
    .usage(AnsiColor::Green.on_default())
    .literal(AnsiColor::Green.on_default())
    .placeholder(AnsiColor::Green.on_default());
