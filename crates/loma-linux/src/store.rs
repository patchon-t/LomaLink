//! เก็บกุญแจประจำเครื่องและรายชื่อ Pod ห้ามเก็บเนื้อหาคลิปบอร์ด

use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::PathBuf,
};

use anyhow::{Context, Result};
use loma_core::{Identity, Pod};

pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn open() -> Result<Self> {
        let base = match std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
            Some(dir) => PathBuf::from(dir),
            None => PathBuf::from(std::env::var_os("HOME").context("ไม่พบ HOME")?).join(".local/share"),
        };
        Self::at(base.join("loma"))
    }

    fn at(dir: PathBuf) -> Result<Self> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .with_context(|| format!("สร้างโฟลเดอร์ {} ไม่ได้", dir.display()))?;
        Ok(Self { dir })
    }

    /// ถ้าไฟล์กุญแจเสียจะแจ้ง ไม่สร้างทับ เพราะการเปลี่ยนตัวตนทำให้ทุกเครื่องไม่รู้จักเครื่องนี้
    pub fn identity(&self) -> Result<Identity> {
        if let Some(bytes) = self.read("identity")? {
            return Identity::from_bytes(&bytes).context("ไฟล์ identity เสียหาย");
        }
        let identity = Identity::generate()?;
        self.write("identity", &identity.to_bytes())?;
        Ok(identity)
    }

    pub fn pod(&self) -> Result<Pod> {
        match self.read("pod")? {
            Some(bytes) => Pod::from_bytes(&bytes).context("ไฟล์ pod เสียหาย"),
            None => Ok(Pod::default()),
        }
    }

    pub fn save_pod(&self, pod: &Pod) -> Result<()> {
        self.write("pod", &pod.to_bytes())
    }

    fn read(&self, name: &str) -> Result<Option<Vec<u8>>> {
        match fs::read(self.dir.join(name)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e).with_context(|| format!("อ่านไฟล์ {name} ไม่ได้")),
        }
    }

    /// เขียนไฟล์ชั่วคราวแล้วสลับชื่อ ไฟดับกลางทางจึงไม่ทำให้ไฟล์เดิมเสีย
    fn write(&self, name: &str, bytes: &[u8]) -> Result<()> {
        let temp = self.dir.join(format!("{name}.tmp"));
        let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, self.dir.join(name))?;
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn identity_is_stable_private_and_never_replaced_when_damaged() {
        let dir = std::env::temp_dir().join(format!("loma-store-{}", std::process::id()));
        let store = Store::at(dir.clone()).unwrap();
        let id = store.identity().unwrap().id();
        assert_eq!(store.identity().unwrap().id(), id);
        let mode = |p: PathBuf| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(dir.join("identity")), 0o600);
        assert_eq!(mode(dir.clone()), 0o700);
        fs::write(dir.join("identity"), b"short").unwrap();
        assert!(store.identity().is_err());
        assert_eq!(fs::read(dir.join("identity")).unwrap(), b"short");
        fs::remove_dir_all(dir).unwrap();
    }
}
