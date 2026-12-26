use std::fs::File;

use super::*;

#[test]
fn a_change_is_noticed_even_if_the_clock_stood_still() {
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), "root = 'one'").unwrap();
    let before = Saved::read(file.path()).unwrap();
    fs::write(file.path(), "root = 'two'").unwrap();
    File::options().write(true).open(file.path()).unwrap().set_modified(before.at).unwrap();
    let after = Saved::read(file.path()).unwrap();
    assert!(before.at == after.at && before != after);
}
