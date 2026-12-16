//! Marks files saved from chats as downloaded, so the OS checks them before
//! they run. macOS quarantines them through the bundle's
//! `LSFileQuarantineEnabled`; Windows needs the Mark of the Web (a
//! `Zone.Identifier` stream, as browsers write), which SmartScreen and Office
//! Protected View read. Linux has no equivalent: saved files are never
//! executable, and the app does not open program-like files itself.
use std::path::Path;

/// "Internet" zone, the zone browsers give downloads.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
const ZONE_IDENTIFIER: &str = "[ZoneTransfer]\r\nZoneId=3\r\n";

/// Best effort: file systems without alternate streams (FAT, exFAT, network
/// shares) cannot carry the mark, and the save still succeeds there.
pub fn mark_downloaded(path: &Path) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, ZONE_IDENTIFIER);
    }
    #[cfg(not(windows))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_mark_names_the_internet_zone() {
        assert!(super::ZONE_IDENTIFIER.starts_with("[ZoneTransfer]\r\n"));
        assert!(super::ZONE_IDENTIFIER.contains("ZoneId=3\r\n"));
    }

    #[cfg(windows)]
    #[test]
    fn saved_files_carry_the_mark_of_the_web() {
        let path =
            std::env::temp_dir().join(format!("twayblade-motw-{}.txt", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"sample").unwrap();
        super::mark_downloaded(&path);
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        assert_eq!(
            std::fs::read_to_string(stream).unwrap(),
            super::ZONE_IDENTIFIER
        );
        let _ = std::fs::remove_file(path);
    }
}
