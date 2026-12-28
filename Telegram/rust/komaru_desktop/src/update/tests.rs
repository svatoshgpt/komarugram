use super::*;
use serde_json::{Value, json};
use std::path::PathBuf;

fn asset(name: &str, data: &[u8]) -> Value {
    json!({"name": name, "size": data.len(),"state":"uploaded",
      "digest":format!("sha256:{:x}", Sha256::digest(data))})
}

fn release(assets: &[Value]) -> Vec<u8> {
    serde_json::to_vec(
        &json!({"tag_name":CHANNEL, "prerelease":true, "draft":false,"assets":assets}),
    )
    .unwrap()
}

#[test]
fn selects_only_complete_newer_pairs() {
    let list = release(&[
        asset("KomaruGram-105.exe", b"a"),
        asset("Updater-107.exe", b"b"),
        asset("KomaruGram-100.exe", b"a"),
        asset("Updater-100.exe", b"b"),
        asset("KomaruGram-99.exe", b"a"),
        asset("Updater-99.exe", b"b"),
    ]);
    assert_eq!(select(&list, 98).unwrap().unwrap().id, 100);
    assert!(select(&list, 100).unwrap().is_none());
    assert!(select(&list, 108).unwrap().is_none());
}

#[test]
fn ignores_other_channels_and_unsafe_names() {
    let mut list = vec![
        asset("KomaruGram-2.exe", b"a"),
        asset("Updater-2.exe", b"b"),
    ];
    let mut feed: Value = serde_json::from_slice(&release(&list)).unwrap();
    for (field, bad) in [
        ("tag_name", json!("core-latest")),
        ("draft", json!(true)),
        ("prerelease", json!(false)),
    ] {
        let original = feed[field].take();
        feed[field] = bad;
        assert!(select(&serde_json::to_vec(&feed).unwrap(), 1).is_err());
        feed[field] = original;
    }
    for (field, bad) in [
        ("name", json!("../KomaruGram-2.exe")),
        ("name", json!("KomaruGram-02.exe")),
        ("size", json!(0)),
        ("size", json!(268435457)),
        ("state", json!("starter")),
        ("digest", json!(null)),
        ("digest", json!("sha256:0")),
    ] {
        let original = list[0][field].take();
        list[0][field] = bad;
        assert!(select(&release(&list), 1).unwrap().is_none());
        list[0][field] = original;
    }
    list.push(list[1].clone());
    assert!(select(&release(&list), 1).is_err());
}

fn old_install() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::write(root.path().join(APP), b"old").unwrap();
    fs::write(root.path().join(UPDATER), b"old updater").unwrap();
    fs::write(root.path().join("unrelated"), b"keep").unwrap();
    root
}

fn pair() -> Package {
    select(
        &release(&[
            asset("KomaruGram-2.exe", b"new"),
            asset("Updater-2.exe", b"new updater"),
        ]),
        1,
    )
    .unwrap()
    .unwrap()
}

fn prepared(root: &Path) -> Pending {
    let stage = tempfile::tempdir_in(root).unwrap();
    fs::write(stage.path().join(APP), b"new").unwrap();
    fs::write(stage.path().join(UPDATER), b"new updater").unwrap();
    let lock = lock_install(root).unwrap();
    Pending {
        stage,
        package: pair(),
        _lock: lock,
    }
}

fn unchanged(root: &Path) {
    assert_eq!(fs::read(root.join(APP)).unwrap(), b"old");
    assert_eq!(fs::read(root.join(UPDATER)).unwrap(), b"old updater");
    assert_eq!(fs::read(root.join("unrelated")).unwrap(), b"keep");
}

#[test]
fn rejects_partial_and_corrupt_downloads_before_execution() {
    use std::io::Write;
    let root = old_install();
    for bad in [b"ne".as_slice(), b"bad", b"new!"] {
        let result = stage(root.path(), pair(), None, |_, file| file.write_all(bad));
        assert_eq!(result.err().unwrap().kind(), ErrorKind::InvalidData);
        unchanged(root.path());
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 3);
    }
}

#[test]
fn detects_changes_between_download_and_restart() {
    let root = old_install();
    let pending = prepared(root.path());
    fs::write(pending.stage.path().join(UPDATER), b"bad updater").unwrap();
    assert!(pending.replace(|_| panic!()).is_err());
    unchanged(root.path());
}

#[test]
fn restores_both_files_when_restart_fails() {
    let root = old_install();
    let pending = prepared(root.path());
    assert!(
        pending
            .replace(|p| {
                assert_eq!(fs::read(p.join(APP))?, b"new");
                assert_eq!(fs::read(p.join(UPDATER))?, b"new updater");
                Err(ErrorKind::PermissionDenied.into())
            })
            .is_err()
    );
    unchanged(root.path());
}

#[test]
fn replaces_the_pair_and_keeps_one_backup() {
    let root = old_install();
    for _ in 0..2 {
        let pending = prepared(root.path());
        pending.replace(|_| Ok(())).unwrap();
        assert_eq!(fs::read(root.path().join(APP)).unwrap(), b"new");
        assert_eq!(fs::read(root.path().join(UPDATER)).unwrap(), b"new updater");
    }
    assert_eq!(
        fs::read_dir(root.path().join(".komaru-rust-previous"))
            .unwrap()
            .count(),
        2
    );
}

#[test]
#[ignore = "requires a verified Windows package"]
fn verified_windows_package() {
    let source = PathBuf::from(std::env::var_os("KOMARU_TEST_PACKAGE").unwrap());
    let root = old_install();
    let client = fs::read(source.join(APP)).unwrap();
    let updater = fs::read(source.join(UPDATER)).unwrap();
    let feed = release(&[
        asset("KomaruGram-2.exe", &client),
        asset("Updater-2.exe", &updater),
    ]);
    let package = select(&feed, 1).unwrap().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let staged = stage(root.path(), package, Some(cache.path()), |asset, file| {
        let src = if asset.name.starts_with("KomaruGram") {
            APP
        } else {
            UPDATER
        };
        io::copy(&mut File::open(source.join(src))?, file)?;
        Ok(())
    })
    .unwrap();
    unchanged(root.path());
    let profile = tempfile::tempdir().unwrap();
    staged
        .replace(|root| {
            checked_run(
                Command::new(root.join(APP))
                    .current_dir(root)
                    .env("LOCALAPPDATA", profile.path())
                    .arg("--check-ui"),
            )
        })
        .unwrap();
    assert_eq!(fs::read(root.path().join(APP)).unwrap(), client);
    assert_eq!(fs::read(root.path().join(UPDATER)).unwrap(), updater);
}

#[test]
fn one_writer_without_locking_the_installed_files() {
    let root = old_install();
    let writer = lock_install(root.path()).unwrap();
    assert!(lock_install(root.path()).is_err());
    unchanged(root.path());
    drop(writer);
    assert!(!root.path().join(".komaru-rust.lock").exists());
    assert!(lock_install(root.path()).is_ok());
}

#[test]
fn running_client_can_be_moved_aside() {
    const CHILD: &str = "KOMARU_TEST_RUNNING_CLIENT";
    if std::env::var_os(CHILD).is_some() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(exe.file_name().unwrap(), APP);
        let root = exe.parent().unwrap();
        let pending = prepared(root);
        pending.replace(|_| Ok(())).unwrap();
        return;
    }
    let root = old_install();
    let exe = root.path().join(APP);
    fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
    checked_run(Command::new(exe).env(CHILD, "1").args([
        "--exact",
        "update::tests::running_client_can_be_moved_aside",
    ]))
    .unwrap();
    assert_eq!(fs::read(root.path().join(APP)).unwrap(), b"new");
}

#[test]
fn locked_client_restores_the_updater_too() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = old_install();
    let pending = prepared(root.path());
    let held = File::options()
        .read(true)
        .share_mode(0)
        .open(root.path().join(APP))
        .unwrap();
    assert!(pending.replace(|_| panic!()).is_err());
    drop(held);
    unchanged(root.path());
}

#[test]
fn child_startup_protocol() {
    const ROLE: &str = "KOMARU_STARTUP_TEST_ROLE";
    if let Ok(role) = std::env::var(ROLE) {
        match role.as_str() {
            "ready" => {
                startup::confirm(Some(2)).unwrap();
                std::thread::sleep(Duration::from_millis(200));
            }
            "wrong-build" => startup::confirm(Some(3)).unwrap(),
            "closed" => (),
            "hung" => std::thread::sleep(Duration::from_secs(30)),
            _ => panic!(),
        }
        return;
    }
    let run = |role: &str, timeout: Duration| {
        startup::launch(
            Command::new(std::env::current_exe().unwrap())
                .env(ROLE, role)
                .args([
                    "--exact",
                    "update::tests::child_startup_protocol",
                    "--quiet",
                ]),
            2,
            timeout,
        )
    };
    run("ready", Duration::from_secs(10)).unwrap();
    for role in ["closed", "wrong-build", "hung"] {
        let root = old_install();
        let pending = prepared(root.path());
        let result = pending.replace(|_| run(role, Duration::from_secs(2)));
        let kind = result.unwrap_err().kind();
        assert_eq!(
            kind,
            if role == "hung" {
                ErrorKind::TimedOut
            } else {
                ErrorKind::Other
            }
        );
        unchanged(root.path());
    }
}

#[test]
fn caches_only_verified_assets_and_repairs_same_size_damage() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let package = pair();
    let file = |name: &str| dir.path().join(name);
    let prepare = |name: &str, body: &[u8]| {
        cache::prepare(
            &package.client,
            &file(name),
            Some(&cache),
            "client.bin",
            |_, dest| dest.write_all(body),
        )
    };
    prepare("initial", b"new").unwrap();
    cache::prepare(
        &package.client,
        &file("hit"),
        Some(&cache),
        "client.bin",
        |_, _| panic!(),
    )
    .unwrap();
    assert_eq!(fs::read(file("hit")).unwrap(), b"new");
    fs::write(cache.join("client.bin"), b"bad").unwrap();
    prepare("repaired", b"new").unwrap();
    assert_eq!(fs::read(cache.join("client.bin")).unwrap(), b"new");
    let changed = serde_json::from_value::<Asset>(asset("KomaruGram-3.exe", b"fix")).unwrap();
    assert!(
        cache::prepare(
            &changed,
            &file("failed"),
            Some(&cache),
            "client.bin",
            |_, dest| dest.write_all(b"bad")
        )
        .is_err()
    );
    assert_eq!(fs::read(cache.join("client.bin")).unwrap(), b"new");
    cache::prepare(
        &changed,
        &file("next"),
        Some(&cache),
        "client.bin",
        |_, dest| dest.write_all(b"fix"),
    )
    .unwrap();
    assert_eq!(fs::read(cache.join("client.bin")).unwrap(), b"fix");
    assert_eq!(fs::read_dir(cache).unwrap().count(), 1);
}

#[test]
fn cache_unavailable_still_accepts_verified_downloads() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let unavailable = dir.path().join("not-a-directory");
    fs::write(&unavailable, b"keep").unwrap();
    cache::prepare(
        &pair().client,
        &dir.path().join(APP),
        Some(&unavailable),
        "client.bin",
        |_, dest| dest.write_all(b"new"),
    )
    .unwrap();
    assert_eq!(fs::read(unavailable).unwrap(), b"keep");
}

#[test]
fn accepts_powershell_signature_only_for_the_original_pair() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let public = STANDARD.decode("MIIBCgKCAQEAvokgTDnbxvilDCRwI2WTBe5mD0wdcnhcJc8ztOG+twoh+nJFL49vgOoMnxXZZgyPozUuGWLsCeP2l7wWeSzV0NOF+IlsT/mpo1sabl5D8xzLArZ2pH+GwAaPy3DSrpGe2cL2x171hd+sqQlA6OoIH+W6ya/apCkPfR/0fF4V1ocb3+GwF0IR6GFrT5pXOe0U/6EJQeJ/+K+4OFLC23EDayu8hcYR7dfJ2JCWEy2m4DNqN34DNOI+KRhFEf5mkGZ9NmEo+C51/MdiR6ocSthFmlHwXCzJTabadvw62p+mQoluMdPC71e9frqK/CXxRv/1CdhikJGldHgQojR8DhPycQIDAQAB").unwrap();
    let mut sig = STANDARD.decode("AbngyQw9IZ3CuEBrOVSNDbFK33UpFeeGY3hMs0svvyvPHwEnseKvdPlt7Q7L0iWdcbUKjsxqKdRByW/soT+1K+pS2iYkm/6W357M1chLHpRvH7Ilhek1DkcmelS6bMKjzKgnT8me9g1Vz/RXdJJqz6zjA0eJoZZciAOU/iMbDlQ7e8jtM6uTEfh4jhJ/R2DuxqSbx/nPSBDKAvVeYbOheYlF7TgMCwzRL0M8SlZBMrZCoRyfu6YlruCsd0oyJfGpZk7DCh887MyNSBHwPkmz0qPleXErDX8fKYPsoSbcn9mWJLWQLz2LFjQGO+FKwKmpI7D5rsAdvUVDthZODdnWvQ==").unwrap();
    let mut package = pair();
    publisher::verify(&package, &public, &sig).unwrap();
    package.id = 3;
    assert!(publisher::verify(&package, &public, &sig).is_err());
    package = pair();
    package.updater.digest = package.client.digest.clone();
    assert!(publisher::verify(&package, &public, &sig).is_err());
    sig[10] ^= 1;
    assert!(publisher::verify(&pair(), &public, &sig).is_err());
    assert!(publisher::verify(&pair(), &public, &[]).is_err());
}

#[test]
fn progress_counts_written_bytes_and_rejects_oversize() {
    use std::io::Write;
    let reports = std::cell::RefCell::new(Vec::new());
    let mut download = publisher::Download {
        writer: Vec::new(),
        total: 8,
        received: 0,
        notify: &|value| reports.borrow_mut().push(value),
    };
    download.write_all(b"ab").unwrap();
    download.write_all(b"cdefgh").unwrap();
    assert!(download.write_all(b"i").is_err());
    assert_eq!(download.writer, b"abcdefgh");
    assert_eq!(*reports.borrow(), [25, 100]);
}
