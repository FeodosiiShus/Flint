use std::path::Path;

use util::paths::home_dir;

use super::folder_place;

#[test]
fn folder_place_is_the_compacted_parent_of_the_folder() {
    let home = home_dir();
    let nested = home.join("work/project");
    assert_eq!(
        folder_place(&nested).as_ref(),
        "~/work",
        "the name stands before its place"
    );
    let direct = home.join("notes");
    assert_eq!(folder_place(&direct).as_ref(), "~");
    assert_eq!(folder_place(Path::new("/code/app")).as_ref(), "/code");
}
