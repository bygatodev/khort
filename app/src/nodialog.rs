//! На телефоні файли вибирає сам Android, тож вікна вибору тут порожні.
use std::path::PathBuf;
pub struct FileDialog;
impl FileDialog {
    pub fn new() -> Self { Self }
    pub fn pick_folder(self) -> Option<PathBuf> { None }
    pub fn pick_folders(self) -> Option<Vec<PathBuf>> { None }
    pub fn pick_files(self) -> Option<Vec<PathBuf>> { None }
    pub fn set_file_name(self, _: &str) -> Self { self }
    pub fn save_file(self) -> Option<std::path::PathBuf> { None }
}
