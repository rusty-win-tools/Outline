// The existing layout/export code only needs geometry from the classic shell.
extern crate self as pulse_ui;
pub use emath as egui;

#[path = r"..\..\..\src\diagram.rs"]
pub mod diagram;
#[path = r"..\..\..\src\export.rs"]
pub mod export;
#[path = r"..\..\..\src\project.rs"]
pub mod project;
#[path = r"..\..\..\src\storage.rs"]
pub mod storage;

use std::{
    fs,
    io::{self, Write},
    path::Path,
};

pub fn save(path: &Path, bytes: Vec<u8>) -> io::Result<()> {
    let pending = path.with_added_extension(format!("{}.pending", std::process::id()));
    let mut file = fs::File::create_new(&pending)?;
    let result = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&pending, path));
    if result.is_err() {
        let _ = fs::remove_file(&pending);
    }
    result
}
