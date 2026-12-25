use base64ct::{Base64, Encoding};
use hyper::{HeaderMap, header::AUTHORIZATION};

use super::{Users, hash_password};

fn headers(scheme: &str, credentials: &str) -> HeaderMap {
    let value = format!("{scheme} {}", Base64::encode_string(credentials.as_bytes()));
    HeaderMap::from_iter([(AUTHORIZATION, value.parse().unwrap())])
}

#[tokio::test]
async fn accepts_only_the_right_password() {
    let lines = [hash_password("ayşe", "a:b").unwrap(), hash_password("bob", "other").unwrap()];
    let users = Users::parse(&format!("# people\n\n{}\n", lines.join("\n"))).unwrap();
    // The second round uses the remembered result.
    for _ in 0..2 {
        assert!(users.accept(&headers("Basic", "ayşe:a:b")).await);
        assert!(users.accept(&headers("bASIC", "bob:other")).await);
        for wrong in ["ayşe:other", "bob:", "bob:Other", "nobody:other", "bob", ":", ""] {
            assert!(!users.accept(&headers("Basic", wrong)).await, "{wrong}");
        }
    }
    assert!(!users.accept(&headers("Bearer", "bob:other")).await);
    assert!(!users.accept(&headers("Basic", &format!("bob:{}", "x".repeat(5000)))).await);
    assert!(!users.accept(&HeaderMap::new()).await);
}

#[test]
fn hashes_are_salted_and_do_not_contain_the_password() {
    let first = hash_password("bob", "hunter2").unwrap();
    assert!(first.starts_with("bob:$argon2id$") && !first.contains("hunter2"));
    assert_ne!(first, hash_password("bob", "hunter2").unwrap());
}

#[test]
fn unusable_files_are_refused_without_repeating_them() {
    let twice = format!("{0}\n{0}", hash_password("bob", "x").unwrap());
    for text in ["", "# nobody\n", "bob\n", "bob:hunter2", "bob:$argon2id$", "bob:$2y$05$hunter2", &twice] {
        let error = Users::parse(text).err().expect(text);
        assert!(!format!("{error:#}").contains("hunter2"), "{error:#}");
    }
}

#[test]
fn unusable_names_and_passwords_are_refused() {
    for (name, password) in [("", "x"), ("a:b", "x"), ("#a", "x"), (" a", "x"), ("a\n", "x"), ("a", "")] {
        assert!(hash_password(name, password).is_err(), "{name:?}");
    }
}
