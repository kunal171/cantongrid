//! Strict DAR manifest parsing is independent of ZIP/protobuf decoding and executes no package code.
use crate::error::MetadataError;
use std::collections::{BTreeMap, BTreeSet};

/// Manifest input is capped before UTF-8 conversion or continuation-line joining.
pub(crate) const MAX_MANIFEST_BYTES: usize = 256 * 1024;
pub(crate) const MAX_PACKAGES: usize = 256;

/// A complete, unambiguous manifest selection. SDK labels are informational, not LF compatibility proof.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Manifest {
    pub main: String,
    pub dalfs: BTreeSet<String>,
}

/// Reject paths that could alias or escape on another platform even though nothing is extracted to disk.
pub(crate) fn safe_path(name: &str) -> bool {
    if name.is_empty()
        || name.len() > 4096
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
        || name.starts_with('/')
    {
        return false;
    }
    let path = name.strip_suffix('/').unwrap_or(name);
    !path.is_empty()
        && path
            .split('/')
            .all(|p| !p.is_empty() && p != "." && p != "..")
}

/// Join JAR continuation lines, case-fold keys and reject sections/duplicates before selecting DALFs.
pub(crate) fn parse(bytes: &[u8]) -> Result<Manifest, MetadataError> {
    if bytes.len() > MAX_MANIFEST_BYTES {
        return Err(MetadataError::Limit);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| MetadataError::Manifest)?;
    let mut logical: Vec<String> = Vec::new();
    let mut ended = false;
    for line in text.lines() {
        if line.is_empty() {
            ended = true;
            continue;
        }
        if ended {
            return Err(MetadataError::Manifest);
        }
        if let Some(rest) = line.strip_prefix(' ') {
            logical
                .last_mut()
                .ok_or(MetadataError::Manifest)?
                .push_str(rest);
        } else {
            logical.push(line.to_owned());
        }
    }
    let mut fields = BTreeMap::new();
    for line in logical {
        let (key, value) = line.split_once(": ").ok_or(MetadataError::Manifest)?;
        if key.is_empty()
            || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            || value.chars().any(char::is_control)
            || fields
                .insert(key.to_ascii_lowercase(), value.to_owned())
                .is_some()
        {
            return Err(MetadataError::Manifest);
        }
    }
    if fields.get("manifest-version").map(String::as_str) != Some("1.0")
        || fields.get("format").map(String::as_str) != Some("daml-lf")
        || fields.get("encryption").map(String::as_str) != Some("non-encrypted")
    {
        return Err(MetadataError::Manifest);
    }
    let main = fields.remove("main-dalf").ok_or(MetadataError::Manifest)?;
    let list = fields.remove("dalfs").ok_or(MetadataError::Manifest)?;
    let mut dalfs = BTreeSet::new();
    for entry in list.split(',').map(str::trim) {
        if !safe_path(entry) || !entry.ends_with(".dalf") || !dalfs.insert(entry.to_owned()) {
            return Err(MetadataError::Manifest);
        }
        if dalfs.len() > MAX_PACKAGES {
            return Err(MetadataError::Limit);
        }
    }
    if !dalfs.contains(&main) {
        return Err(MetadataError::Manifest);
    }
    Ok(Manifest { main, dalfs })
}

#[cfg(test)]
mod tests;
