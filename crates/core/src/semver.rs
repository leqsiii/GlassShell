//! Semantic Versioning (`MAJOR.MINOR.PATCH[-prerelease][+build]`) parsing and comparison.

use std::cmp::Ordering;
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreId {
    Numeric(u64),
    AlphaNum(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::AlphaNum(_)) => Ordering::Less,
            (Self::AlphaNum(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::AlphaNum(a), Self::AlphaNum(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub prerelease: Vec<PreId>,
}

impl SemVer {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw
            .trim()
            .strip_prefix('v')
            .or_else(|| raw.trim().strip_prefix('V'))
            .unwrap_or(raw.trim());
        let without_build = trimmed.split('+').next()?;
        let (core, pre_str) = match without_build.split_once('-') {
            Some((c, p)) => (c, Some(p)),
            None => (without_build, None),
        };
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u64>().ok()?;
        let minor = parts.next()?.parse::<u64>().ok()?;
        let patch = parts.next()?.parse::<u64>().ok()?;
        if parts.next().is_some() {
            return None;
        }
        let mut prerelease = Vec::new();
        if let Some(p) = pre_str {
            if p.is_empty() {
                return None;
            }
            for seg in p.split('.') {
                if seg.is_empty() {
                    return None;
                }
                if let Ok(n) = seg.parse::<u64>() {
                    prerelease.push(PreId::Numeric(n));
                } else {
                    prerelease.push(PreId::AlphaNum(seg.to_string()));
                }
            }
        }
        Some(Self {
            major,
            minor,
            patch,
            prerelease,
        })
    }

    pub fn is_prerelease(&self) -> bool {
        !self.prerelease.is_empty()
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)?;
        if !self.prerelease.is_empty() {
            write!(f, "-")?;
            for (idx, id) in self.prerelease.iter().enumerate() {
                if idx > 0 {
                    write!(f, ".")?;
                }
                match id {
                    PreId::Numeric(n) => write!(f, "{n}")?,
                    PreId::AlphaNum(s) => write!(f, "{s}")?,
                }
            }
        }
        Ok(())
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        match self.major.cmp(&other.major) {
            Ordering::Equal => {}
            ord => return ord,
        }
        match self.minor.cmp(&other.minor) {
            Ordering::Equal => {}
            ord => return ord,
        }
        match self.patch.cmp(&other.patch) {
            Ordering::Equal => {}
            ord => return ord,
        }
        match (self.prerelease.is_empty(), other.prerelease.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater, // 1.0.0 > 1.0.0-beta.1
            (false, true) => Ordering::Less,
            (false, false) => {
                let len = self.prerelease.len().min(other.prerelease.len());
                for i in 0..len {
                    match self.prerelease[i].cmp(&other.prerelease[i]) {
                        Ordering::Equal => {}
                        ord => return ord,
                    }
                }
                self.prerelease.len().cmp(&other.prerelease.len())
            }
        }
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_orders_semver_with_prereleases() {
        let v100 = SemVer::parse("v1.0.0").unwrap();
        let v100_b1 = SemVer::parse("1.0.0-beta.1").unwrap();
        let v100_b2 = SemVer::parse("1.0.0-beta.2").unwrap();
        let v100_rc1 = SemVer::parse("1.0.0-rc.1+20261206").unwrap();
        let v110 = SemVer::parse("1.1.0").unwrap();

        assert!(v100_b1 < v100_b2);
        assert!(v100_b2 < v100_rc1);
        assert!(v100_rc1 < v100);
        assert!(v100 < v110);
        assert!(v100_b1.is_prerelease());
        assert!(!v100.is_prerelease());
        assert!(SemVer::parse("invalid").is_none());
    }
}
