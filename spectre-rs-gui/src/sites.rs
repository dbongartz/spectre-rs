//! The sites the user asked to remember: name, password type and counter, never a password.
//!
//! Nothing is saved until the user remembers a first site.

use std::io::{self, Write};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use spectre_rs_core::ResultType;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub name: String,
    pub result_type: ResultType,
    pub counter: NonZeroU32,
}

/// The remembered sites, sorted by name, and the file they are kept in.
pub struct SiteList {
    sites: Vec<Site>,
    /// `None` if there is nowhere to save to, or the existing file couldn't be read and so
    /// mustn't be overwritten.
    path: Option<PathBuf>,
}

/// The file's layout.
#[derive(Serialize, Deserialize)]
struct SiteFile {
    sites: Vec<SiteEntry>,
}

#[derive(Serialize, Deserialize)]
struct SiteEntry {
    name: String,
    #[serde(rename = "type")]
    result_type: String,
    counter: NonZeroU32,
}

impl SiteList {
    /// Reads the list at `path`. A missing file is an empty list.
    ///
    /// On an error the returned list is empty and won't be saved, so the file stays as it is.
    pub fn load(path: Option<PathBuf>) -> (Self, io::Result<()>) {
        let sites = match path.as_deref().map(read) {
            None => Ok(Vec::new()),
            Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Some(result) => result,
        };
        match sites {
            Ok(sites) => (Self::sorted(sites, path), Ok(())),
            Err(error) => (Self::sorted(Vec::new(), None), Err(error)),
        }
    }

    fn sorted(mut sites: Vec<Site>, path: Option<PathBuf>) -> Self {
        sites.sort_by(|a, b| a.name.cmp(&b.name));
        sites.dedup_by(|a, b| a.name == b.name);
        Self { sites, path }
    }

    pub fn find(&self, name: &str) -> Option<&Site> {
        let index = self.position(name).ok()?;
        Some(&self.sites[index])
    }

    /// The other sites whose name contains `query`, those starting with it first.
    pub fn suggestions(&self, query: &str) -> Vec<&Site> {
        let query = query.to_lowercase();
        let mut matches: Vec<_> = self
            .sites
            .iter()
            .filter_map(|site| Some((site.name.to_lowercase().find(&query)?, site)))
            .filter(|(_, site)| site.name.to_lowercase() != query)
            .collect();
        matches.sort_by_key(|(position, _)| *position != 0);
        matches.into_iter().map(|(_, site)| site).collect()
    }

    /// Adds `site`, or replaces the one with the same name.
    pub fn remember(&mut self, site: Site) -> io::Result<()> {
        match self.position(&site.name) {
            Ok(index) if self.sites[index] == site => return Ok(()),
            Ok(index) => self.sites[index] = site,
            Err(index) => self.sites.insert(index, site),
        }
        self.save()
    }

    /// Adds the sites whose names are new, leaving the others as they are. Returns how many.
    pub fn add_new(&mut self, sites: Vec<Site>) -> io::Result<usize> {
        let before = self.sites.len();
        for site in sites {
            if let Err(index) = self.position(&site.name) {
                self.sites.insert(index, site);
            }
        }
        let added = self.sites.len() - before;
        if added > 0 {
            self.save()?;
        }
        Ok(added)
    }

    pub fn forget(&mut self, name: &str) -> io::Result<()> {
        if let Ok(index) = self.position(name) {
            self.sites.remove(index);
            self.save()?;
        }
        Ok(())
    }

    fn position(&self, name: &str) -> Result<usize, usize> {
        self.sites
            .binary_search_by(|site| site.name.as_str().cmp(name))
    }

    fn save(&self) -> io::Result<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::other("the site list can't be saved here"))?;
        let entries = self.sites.iter().map(|site| SiteEntry {
            name: site.name.clone(),
            result_type: site.result_type.name().to_owned(),
            counter: site.counter,
        });
        let file = SiteFile {
            sites: entries.collect(),
        };
        write_private(path, &serde_json::to_vec_pretty(&file)?)
    }
}

fn read(path: &Path) -> io::Result<Vec<Site>> {
    let file: SiteFile = serde_json::from_slice(&std::fs::read(path)?)?;
    let sites = file.sites.into_iter().map(|entry| {
        let result_type = ResultType::from_name(&entry.result_type)
            .ok_or_else(|| io::Error::other(format!("unknown type {:?}", entry.result_type)))?;
        Ok(Site {
            name: entry.name,
            result_type,
            counter: entry.counter,
        })
    });
    sites.collect()
}

/// Replaces the file in one step, so a crash can't leave half of it, readable only by the user,
/// since it shows where they have accounts.
fn write_private(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(directory) = path.parent() {
        std::fs::create_dir_all(directory)?;
    }
    let temporary = path.with_extension("tmp");
    // Left over from a crash, perhaps; its permissions wouldn't change if it were reused.
    if let Err(error) = std::fs::remove_file(&temporary)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temporary)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, path)
}

/// The usable sites of a Spectre export, and the names of those left out.
#[derive(Debug, PartialEq, Eq)]
pub struct Import {
    pub sites: Vec<Site>,
    pub skipped: Vec<String>,
}

/// Reads the `.mpjson` file other Spectre and Master Password apps export.
///
/// Sites are skipped if this app would give a different password for them: those using an older
/// version of the algorithm, a time-based counter, or a password the user chose themselves.
pub fn parse_export(json: &[u8]) -> serde_json::Result<Import> {
    #[derive(Deserialize)]
    struct Export {
        sites: std::collections::BTreeMap<String, ExportedSite>,
    }
    #[derive(Deserialize)]
    struct ExportedSite {
        #[serde(rename = "type")]
        result_type: u32,
        counter: u32,
        algorithm: u32,
    }

    let export: Export = serde_json::from_slice(json)?;
    let mut import = Import {
        sites: Vec::new(),
        skipped: Vec::new(),
    };
    for (name, site) in export.sites {
        let result_type = match site.result_type {
            16 => Some(ResultType::Maximum),
            17 => Some(ResultType::Long),
            18 => Some(ResultType::Medium),
            19 => Some(ResultType::Short),
            20 => Some(ResultType::Basic),
            21 => Some(ResultType::Pin),
            _ => None,
        };
        match (result_type, NonZeroU32::new(site.counter), site.algorithm) {
            (Some(result_type), Some(counter), 3) => import.sites.push(Site {
                name,
                result_type,
                counter,
            }),
            _ => import.skipped.push(name),
        }
    }
    Ok(import)
}

#[cfg(test)]
pub fn site(name: &str, result_type: ResultType, counter: u32) -> Site {
    Site {
        name: name.to_owned(),
        result_type,
        counter: NonZeroU32::new(counter).unwrap(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of its own for each test, removed afterwards.
    struct TestDir(PathBuf);

    impl TestDir {
        fn new(test: &str) -> Self {
            let name = format!("spectre-rs-{test}-{}", std::process::id());
            Self(std::env::temp_dir().join(name))
        }

        fn file(&self) -> Option<PathBuf> {
            Some(self.0.join("sites.json"))
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn load(dir: &TestDir) -> SiteList {
        let (sites, result) = SiteList::load(dir.file());
        result.unwrap();
        sites
    }

    #[test]
    fn remembers_across_restarts() {
        let dir = TestDir::new("restart");
        let mut sites = load(&dir);
        sites.remember(site("b.com", ResultType::Pin, 1)).unwrap();
        sites.remember(site("a.com", ResultType::Long, 1)).unwrap();
        sites.remember(site("a.com", ResultType::Basic, 3)).unwrap();
        sites.remember(site("c.com", ResultType::Long, 1)).unwrap();
        sites.forget("c.com").unwrap();

        let sites = load(&dir);
        assert_eq!(
            sites.sites,
            [
                site("a.com", ResultType::Basic, 3),
                site("b.com", ResultType::Pin, 1)
            ]
        );
        assert_eq!(sites.find("a.com"), Some(&sites.sites[0]));
        assert_eq!(sites.find("a.co"), None);
    }

    #[test]
    fn importing_keeps_existing_settings() {
        let dir = TestDir::new("import");
        let mut sites = load(&dir);
        sites.remember(site("a.com", ResultType::Pin, 5)).unwrap();
        let imported = ["a.com", "b.com"].map(|name| site(name, ResultType::Long, 1));
        assert_eq!(sites.add_new(imported.to_vec()).unwrap(), 1);
        assert_eq!(
            load(&dir).find("a.com"),
            Some(&site("a.com", ResultType::Pin, 5))
        );
        assert!(load(&dir).find("b.com").is_some());
    }

    #[test]
    fn writes_nothing_until_asked_to() {
        let dir = TestDir::new("untouched");
        load(&dir).forget("a.com").unwrap();
        assert!(!dir.0.exists());
    }

    #[cfg(unix)]
    #[test]
    fn file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TestDir::new("private");
        let mut sites = load(&dir);
        sites.remember(site("a.com", ResultType::Long, 1)).unwrap();
        let mode = dir.file().unwrap().metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn unreadable_file_is_not_overwritten() {
        let dir = TestDir::new("corrupt");
        std::fs::create_dir_all(&dir.0).unwrap();
        for content in [
            "not json",
            r#"{"sites":[{"name":"a","type":"new","counter":1}]}"#,
        ] {
            std::fs::write(dir.file().unwrap(), content).unwrap();
            let (mut sites, result) = SiteList::load(dir.file());
            assert!(result.is_err());
            let remembered = sites.remember(site("a.com", ResultType::Long, 1));
            assert!(remembered.is_err());
            let after = std::fs::read_to_string(dir.file().unwrap()).unwrap();
            assert_eq!(after, content);
        }
    }

    #[test]
    fn suggests_prefixes_first() {
        let sites = ["mygit.org", "github.com", "GitLab.com", "a.com"];
        let sites = sites.map(|name| site(name, ResultType::Long, 1));
        let sites = SiteList::sorted(sites.to_vec(), None);
        let names = |query| -> Vec<_> {
            let suggestions = sites.suggestions(query);
            suggestions.iter().map(|site| site.name.as_str()).collect()
        };
        assert_eq!(names("git"), ["GitLab.com", "github.com", "mygit.org"]);
        assert_eq!(names("github.com"), [""; 0]);
        assert_eq!(names("").len(), 4);
    }

    #[test]
    fn imports_only_sites_that_give_the_same_password() {
        let import = parse_export(
            br#"{
                "export": {"format": 2, "redacted": true},
                "user": {"full_name": "Robert Lee Mitchell", "algorithm": 3},
                "sites": {
                    "good.com": {"type": 18, "counter": 2, "algorithm": 3, "uses": 7},
                    "old.com": {"type": 17, "counter": 1, "algorithm": 0},
                    "own.com": {"type": 1056, "counter": 1, "algorithm": 3},
                    "totp.com": {"type": 17, "counter": 0, "algorithm": 3}
                }
            }"#,
        )
        .unwrap();
        assert_eq!(import.sites, [site("good.com", ResultType::Medium, 2)]);
        assert_eq!(import.skipped, ["old.com", "own.com", "totp.com"]);
        assert!(parse_export(b"nonsense").is_err());
    }
}
