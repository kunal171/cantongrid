use super::*;
#[test]
fn rejects_remote_implicit_and_override_connections_without_network_calls() {
    for input in [
        "host=remote user=x dbname=x",
        "user=x dbname=x",
        "host=/tmp user=x dbname=x",
        "host=127.0.0.1,remote user=x dbname=x",
        "host=127.0.0.1 hostaddr=192.0.2.1 user=x dbname=x",
        "host=127.0.0.1 user=x dbname=x options=-csearch_path=public",
        "host=127.0.0.1 user=x dbname=x sslmode=require",
    ] {
        assert!(local_config(input).is_err());
    }
    assert!(local_config("host=127.0.0.1 user=x dbname=x password=synthetic").is_ok());
    assert!(local_config("host=::1 user=x dbname=x").is_ok());
    assert!(connect_env("HOME").is_err());
    let first = identity_local("host=127.0.0.1 port=5441 user=reader dbname=source password=first")
        .unwrap();
    assert_eq!(
        first,
        identity_local("host=127.0.0.1 port=5441 user=reader dbname=source password=rotated")
            .unwrap()
    );
    assert_ne!(
        first,
        identity_local("host=127.0.0.1 port=5442 user=reader dbname=source password=first")
            .unwrap()
    );
    assert!(!first.contains("password") && !first.contains("first"));
    assert!(!DatabaseError::Connection.to_string().contains("synthetic"));
}

#[test]
fn physical_identity_normalizes_default_ports_and_rejects_missing_scope() {
    let identity = identity_local("postgresql://reader:synthetic@127.0.0.1/source").unwrap();
    assert_eq!(
        identity_local("host=127.0.0.1 port=5432 user=reader dbname=source").unwrap(),
        identity
    );
    for settings in [
        "host=127.0.0.1 user=another_reader dbname=source",
        "host=127.0.0.1 user=reader dbname=another_source",
        "host=::1 user=reader dbname=source",
    ] {
        assert_ne!(identity_local(settings).unwrap(), identity);
    }
    for settings in [
        "host=127.0.0.1 dbname=source",
        "host=127.0.0.1 user=reader",
        "postgresql://reader:synthetic@localhost/source",
        "host=127.0.0.1,::1 user=reader dbname=source",
    ] {
        assert_eq!(
            identity_local(settings).err(),
            Some(DatabaseError::Configuration)
        );
    }
    assert_eq!(
        identity_env("CANTONGRID_lowercase").err(),
        Some(DatabaseError::Configuration)
    );
}
