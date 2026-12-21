use super::*;

const HEADER: &str = "Manifest-Version: 1.0\r\nFormat: daml-lf\r\nEncryption: non-encrypted\r\n";

/// Continuations append bytes without adding spaces; case-insensitive keys remain unique.
#[test]
fn folded_manifest_preserves_main_and_dependency_paths() {
    let text = format!(
        "{HEADER}Main-Dalf: project/main.dalf\r\nDalfs: project/main.dalf,\r\n project/dependency.dalf\r\n\r\n"
    );
    let manifest = parse(text.as_bytes()).unwrap();
    assert_eq!(manifest.main, "project/main.dalf");
    assert_eq!(manifest.dalfs.len(), 2);
    assert!(manifest.dalfs.contains("project/dependency.dalf"));
    assert!(parse(format!("{text}Name: section\n").as_bytes()).is_err());
}

/// Ambiguous identities, duplicate packages, malformed encryption and absent main packages fail.
#[test]
fn malformed_manifests_never_choose_an_arbitrary_package() {
    for tail in [
        "Main-Dalf: a.dalf\nmain-dalf: b.dalf\nDalfs: a.dalf,b.dalf\n",
        "Main-Dalf: a.dalf\nDalfs: a.dalf,a.dalf\n",
        "Main-Dalf: a.dalf\nDalfs: b.dalf\n",
        "Main-Dalf: ../a.dalf\nDalfs: ../a.dalf\n",
        "Main-Dalf: a.dalf\nDalfs: a.dalf,\n",
        "Dalfs: a.dalf\n",
    ] {
        assert!(parse(format!("{HEADER}{tail}").as_bytes()).is_err());
    }
    assert!(parse(b" continuation without a preceding line").is_err());
    assert!(parse(&[0xff]).is_err());
    assert_eq!(
        parse(&vec![b'a'; MAX_MANIFEST_BYTES + 1]),
        Err(MetadataError::Limit)
    );
}

/// Portable archive paths must not depend on filesystem normalization or path traversal.
#[test]
fn unsafe_and_ambiguous_paths_are_rejected() {
    for name in [
        "",
        "/main.dalf",
        "../main.dalf",
        "a/../main.dalf",
        "a//b.dalf",
        "./a.dalf",
        "C:/a.dalf",
        "a\\b.dalf",
        "a\0b.dalf",
        "/",
    ] {
        assert!(!safe_path(name));
    }
    assert!(safe_path("package/main.dalf"));
    assert!(safe_path("META-INF/"));
}

#[test]
fn package_budget_accepts_the_exact_limit_and_rejects_one_more() {
    let document = |count| {
        let dalfs = (0..count)
            .map(|i| format!("deps/{i}.dalf"))
            .collect::<Vec<_>>()
            .join(",");
        format!("{HEADER}Main-Dalf: deps/0.dalf\nDalfs: {dalfs}\n")
    };
    assert_eq!(
        parse(document(MAX_PACKAGES).as_bytes())
            .unwrap()
            .dalfs
            .len(),
        MAX_PACKAGES
    );
    assert_eq!(
        parse(document(MAX_PACKAGES + 1).as_bytes()),
        Err(MetadataError::Limit)
    );
}

#[test]
fn malformed_encoding_and_orphan_continuations_fail_before_package_selection() {
    let normal = format!("{HEADER}Main-Dalf: a.dalf\nDalfs: a.dalf\n");
    assert_eq!(parse(b"\xff"), Err(MetadataError::Manifest));
    assert_eq!(
        parse(format!(" orphan\n{normal}").as_bytes()),
        Err(MetadataError::Manifest)
    );
    assert_eq!(
        parse(
            normal
                .replace("Manifest-Version", "Manifest Version")
                .as_bytes()
        ),
        Err(MetadataError::Manifest)
    );

    let mut padded = normal;
    let field = "Note: ";
    let padding = MAX_MANIFEST_BYTES - padded.len() - field.len() - 1;
    padded.push_str(field);
    padded.push_str(&"x".repeat(padding));
    padded.push('\n');
    assert_eq!(padded.len(), MAX_MANIFEST_BYTES);
    assert_eq!(parse(padded.as_bytes()).unwrap().main, "a.dalf");
    padded.push('\n');
    assert_eq!(parse(padded.as_bytes()), Err(MetadataError::Limit));
}
