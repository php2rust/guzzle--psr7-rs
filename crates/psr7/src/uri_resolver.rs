//! Port of UriResolver.php: resolves a URI reference against a base URI
//! (RFC 3986 section 5) and makes a target URI relative to a base.
//!
//! Upstream: guzzlehttp/psr7 src/UriResolver.php

use php2rs_compatibility_tools::value::Thrown;
use psr_http_message::Uri as PsrUri;

use crate::rfc3986::split_on;
use crate::uri::{self, raw_path};

/// `UriResolver::removeDotSegments($path)` (RFC 3986 section 5.2.4).
pub fn remove_dot_segments(path: &[u8]) -> Vec<u8> {
    if path.is_empty() || path == b"/" {
        return path.to_vec();
    }
    let segments = split_on(path, b"/");
    // The first segment of an absolute path is the empty root marker
    // producing the leading slash: it is never popped.
    let floor = usize::from(segments[0].is_empty());
    let mut results: Vec<&[u8]> = Vec::new();
    for segment in &segments {
        if *segment == b".." {
            if results.len() > floor {
                results.pop();
            }
        } else if *segment != b"." {
            results.push(segment);
        }
    }
    let mut new_path = results.join(&b'/');
    let last = segments.last().copied().unwrap_or_default();
    if path.starts_with(b"/") && !new_path.starts_with(b"/") {
        // Re-add the leading slash if necessary for cases like "/.."
        new_path.insert(0, b'/');
    } else if !new_path.is_empty() && (last == b"." || last == b"..") {
        // Add the trailing slash if necessary
        new_path.push(b'/');
    }
    new_path
}

/// `UriResolver::guardedPath($uri, $path)`: a path that keeps its
/// meaning in a URI without an authority.
pub fn guarded_path(uri: &PsrUri, path: &[u8]) -> Vec<u8> {
    if !uri.get_authority().as_bytes().is_empty() {
        return path.to_vec();
    }
    if path.starts_with(b"//") {
        let scheme = uri.get_scheme();
        if uri::is_guzzle_uri(uri) && matches!(scheme.as_bytes(), b"http" | b"https") {
            return path.to_vec();
        }
        let mut guarded = b"/.".to_vec();
        guarded.extend_from_slice(path);
        return guarded;
    }
    if uri.get_scheme().as_bytes().is_empty() && first_segment(path).contains(&b':') {
        let mut guarded = b"./".to_vec();
        guarded.extend_from_slice(path);
        return guarded;
    }
    path.to_vec()
}

/// `explode('/', $path, 2)[0]`.
fn first_segment(path: &[u8]) -> &[u8] {
    path.split(|&b| b == b'/').next().unwrap_or_default()
}

/// `UriResolver::resolve($base, $rel)`: the target URI of the reference
/// `rel` against `base`.
pub fn resolve(base: &PsrUri, rel: &PsrUri) -> Result<PsrUri, Thrown> {
    if rel.to_php_string().as_bytes().is_empty() {
        // The same base URI instance for this same-document reference.
        return Ok(base.clone());
    }
    if !rel.get_scheme().as_bytes().is_empty() {
        let path = remove_dot_segments(&raw_path(rel));
        return rel.with_path(&guarded_path(rel, &path));
    }
    if !rel.get_authority().as_bytes().is_empty() {
        return rel
            .with_scheme(base.get_scheme().as_bytes())?
            .with_path(&remove_dot_segments(&raw_path(rel)));
    }
    let rel_path = raw_path(rel);
    if rel_path.is_empty() {
        // The base path is used as-is per RFC 3986 section 5.2.2.
        let query = if rel.get_query().as_bytes().is_empty() {
            base.get_query()
        } else {
            rel.get_query()
        };
        return Ok(base
            .with_query(query.as_bytes())?
            .with_fragment(rel.get_fragment().as_bytes()));
    }
    let target_path = if rel_path.starts_with(b"/") {
        rel_path
    } else {
        let base_path = raw_path(base);
        if !base.get_authority().as_bytes().is_empty() && base_path.is_empty() {
            let mut target = b"/".to_vec();
            target.extend_from_slice(&rel_path);
            target
        } else {
            match base_path.iter().rposition(|&b| b == b'/') {
                None => rel_path,
                Some(last_slash) => {
                    let mut target = base_path[..=last_slash].to_vec();
                    target.extend_from_slice(&rel_path);
                    target
                }
            }
        }
    };
    let target_path = remove_dot_segments(&target_path);
    Ok(base
        .with_path(&guarded_path(base, &target_path))?
        .with_query(rel.get_query().as_bytes())?
        .with_fragment(rel.get_fragment().as_bytes()))
}

/// `UriResolver::relativize($base, $target)`: the shortest reference
/// that resolves to `target` against `base`.
pub fn relativize(base: &PsrUri, target: &PsrUri) -> Result<PsrUri, Thrown> {
    let target_scheme = target.get_scheme();
    if !target_scheme.as_bytes().is_empty()
        && (base.get_scheme().as_bytes() != target_scheme.as_bytes()
            || target.get_authority().as_bytes().is_empty()
                && !base.get_authority().as_bytes().is_empty())
    {
        return Ok(target.clone());
    }
    if uri::is_relative_path_reference(&**target) {
        // As the target is already highly relative we return it as-is.
        return Ok(target.clone());
    }
    let target_authority = target.get_authority();
    if !target_authority.as_bytes().is_empty()
        && base.get_authority().as_bytes() != target_authority.as_bytes()
    {
        return target.with_scheme(b"");
    }
    // A same-authority target with an empty path can only be expressed by
    // a network-path reference (RFC 3986 section 5.2.2).
    if needs_network_path_reference(base, target) {
        return target.with_scheme(b"");
    }
    // Remove the path before the authority: a path starting with two
    // slashes would make the URI invalid, and so would a relative path
    // set before the authority is gone.
    let empty_path_uri = target
        .with_scheme(b"")?
        .with_path(b"")?
        .with_user_info(b"", None)?
        .with_port(None)?
        .with_host(b"")?;
    if raw_path(base) != raw_path(target) {
        return empty_path_uri.with_path(&get_relative_path(base, target));
    }
    if base.get_query().as_bytes() == target.get_query().as_bytes()
        && (!target.get_fragment().as_bytes().is_empty()
            || base.get_fragment().as_bytes().is_empty())
    {
        // Only the target fragment is left.
        return empty_path_uri.with_query(b"");
    }
    // If the base URI has a query or fragment that the target lacks, an
    // empty path reference would inherit that base component.
    if target.get_query().as_bytes().is_empty() {
        let target_path = raw_path(target);
        let mut last_segment = target_path
            .split(|&b| b == b'/')
            .next_back()
            .unwrap_or_default()
            .to_vec();
        // A reference to an empty last segment, or to a segment with a
        // colon, must be prefixed with "./".
        if last_segment.is_empty() || last_segment.contains(&b':') {
            last_segment.splice(0..0, b"./".iter().copied());
        }
        return empty_path_uri.with_path(&last_segment);
    }
    Ok(empty_path_uri)
}

fn needs_network_path_reference(base: &PsrUri, target: &PsrUri) -> bool {
    if target.get_authority().as_bytes().is_empty() || !raw_path(target).is_empty() {
        return false;
    }
    let (base_query, target_query) = (base.get_query(), target.get_query());
    !raw_path(base).is_empty()
        || (!base_query.as_bytes().is_empty() && target_query.as_bytes().is_empty())
        || (!base.get_fragment().as_bytes().is_empty()
            && target.get_fragment().as_bytes().is_empty()
            && base_query.as_bytes() == target_query.as_bytes())
}

fn get_relative_path(base: &PsrUri, target: &PsrUri) -> Vec<u8> {
    let base_path = raw_path(base);
    let target_path = raw_path(target);
    let mut source_segments: Vec<&[u8]> = split_on(&base_path, b"/");
    let mut target_segments: Vec<&[u8]> = split_on(&target_path, b"/");
    source_segments.pop();
    let target_last_segment = target_segments.pop().unwrap_or_default();
    let common = source_segments
        .iter()
        .zip(&target_segments)
        .take_while(|(s, t)| s == t)
        .count();
    let source_left = source_segments.len() - common;
    let mut segments: Vec<&[u8]> = target_segments[common..].to_vec();
    segments.push(target_last_segment);
    let mut relative_path = b"../".repeat(source_left);
    relative_path.extend_from_slice(&segments.join(&b'/'));
    // A reference to an empty last segment or an empty first sub-segment
    // must be prefixed with "./", as must a first segment with a colon.
    if relative_path.is_empty() || first_segment(&relative_path).contains(&b':') {
        relative_path.splice(0..0, b"./".iter().copied());
    } else if relative_path.starts_with(b"/") {
        if !base.get_authority().as_bytes().is_empty() && base_path.is_empty() {
            // resolve() adds an extra slash here, so do not add one.
            relative_path.insert(0, b'.');
        } else {
            relative_path.splice(0..0, b"./".iter().copied());
        }
    }
    relative_path
}
