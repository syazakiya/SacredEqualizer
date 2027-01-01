//! ReplaceFileW can take inherited permissions from the staging directory.
//! Preserve the destination DACL on the staged file before publishing it.
use std::{
    fs::File,
    io,
    os::windows::io::AsRawHandle,
    ptr::{addr_of_mut, null_mut},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::{Authorization::*, *},
    Storage::FileSystem::FILE_GENERIC_READ,
};

struct Descriptor(Vec<usize>);
impl Descriptor {
    fn read(file: &File) -> io::Result<Self> {
        let mut size = 0;
        // GetKernelObjectSecurity returns a self-relative, DWORD-aligned SD.
        unsafe {
            GetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                null_mut(),
                0,
                &mut size,
            );
            if size == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut sd = Self(vec![0; (size as usize).div_ceil(size_of::<usize>())]);
            if GetKernelObjectSecurity(
                file.as_raw_handle(),
                DACL_SECURITY_INFORMATION,
                sd.ptr(),
                size,
                &mut size,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(sd)
        }
    }
    fn ptr(&mut self) -> PSECURITY_DESCRIPTOR {
        self.0.as_mut_ptr().cast()
    }
    fn acl(&mut self) -> io::Result<*mut ACL> {
        let (mut present, mut defaulted, mut acl) = (0, 0, null_mut());
        if unsafe { GetSecurityDescriptorDacl(self.ptr(), &mut present, &mut acl, &mut defaulted) }
            == 0
            || present == 0
            || acl.is_null()
        {
            return Err(io::Error::other("DACL"));
        }
        Ok(acl)
    }
    fn protected(&mut self) -> io::Result<bool> {
        let (mut control, mut revision) = (0, 0);
        if unsafe { GetSecurityDescriptorControl(self.ptr(), &mut control, &mut revision) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(control & SE_DACL_PROTECTED != 0)
    }
    fn missing(&mut self) -> io::Result<bool> {
        // Do not propose repairing custom, protected or deny-based policies.
        if self.protected()? {
            return Ok(false);
        }
        let acl = self.acl()?;
        let mut system = false;
        let mut admins = false;
        // The ACL and its entries belong to this live, OS-supplied descriptor.
        unsafe {
            for i in 0..(*acl).AceCount {
                let mut entry = null_mut();
                if GetAce(acl, i.into(), &mut entry) == 0 {
                    return Err(io::Error::last_os_error());
                }
                let header = &*entry.cast::<ACE_HEADER>();
                if header.AceType != 0 || u32::from(header.AceFlags) & INHERITED_ACE == 0 {
                    return Ok(false);
                }
                let ace = entry.cast::<ACCESS_ALLOWED_ACE>();
                let sid = addr_of_mut!((*ace).SidStart).cast();
                if [
                    WinLocalServiceSid,
                    WinBuiltinUsersSid,
                    WinAuthenticatedUserSid,
                    WinWorldSid,
                ]
                .iter()
                .any(|&kind| IsWellKnownSid(sid, kind) != 0)
                {
                    return Ok(false);
                }
                system |= IsWellKnownSid(sid, WinLocalSystemSid) != 0;
                admins |= IsWellKnownSid(sid, WinBuiltinAdministratorsSid) != 0;
            }
        }
        Ok(system && admins)
    }
}

pub(super) fn copy(from: &File, to: &File) -> io::Result<()> {
    let mut sd = Descriptor::read(from)?;
    sd.acl()?;
    let flags = DACL_SECURITY_INFORMATION
        | if sd.protected()? {
            PROTECTED_DACL_SECURITY_INFORMATION
        } else {
            0
        };
    if unsafe { SetKernelObjectSecurity(to.as_raw_handle(), flags, sd.ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn missing_reader(file: &File) -> io::Result<bool> {
    Descriptor::read(file)?.missing()
}

pub(super) fn repair(file: &File) -> io::Result<()> {
    let mut sd = Descriptor::read(file)?;
    if !sd.missing()? {
        return Err(io::Error::other("DACL changed"));
    }
    let mut sid = [0u32; 17];
    let mut size = SECURITY_MAX_SID_SIZE;
    let mut grant = EXPLICIT_ACCESS_W {
        grfAccessPermissions: FILE_GENERIC_READ,
        grfAccessMode: GRANT_ACCESS,
        ..Default::default()
    };
    let mut merged = null_mut();
    // Use the verified handle throughout. No path-based ACL changes, no
    // inheritance reset and no write permission for the audio service.
    unsafe {
        if CreateWellKnownSid(
            WinLocalServiceSid,
            null_mut(),
            sid.as_mut_ptr().cast(),
            &mut size,
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        BuildTrusteeWithSidW(&mut grant.Trustee, sid.as_mut_ptr().cast());
        let err = SetEntriesInAclW(1, &grant, sd.acl()?, &mut merged);
        if err != 0 {
            return Err(io::Error::from_raw_os_error(err as i32));
        }
        let mut absolute = SECURITY_DESCRIPTOR::default();
        let ptr = addr_of_mut!(absolute).cast();
        let result = if InitializeSecurityDescriptor(ptr, 1) != 0
            && SetSecurityDescriptorDacl(ptr, 1, merged, 0) != 0
            && SetKernelObjectSecurity(file.as_raw_handle(), DACL_SECURITY_INFORMATION, ptr) != 0
        {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        };
        LocalFree(merged.cast());
        result
    }
}

#[cfg(test)]
pub(crate) fn restricted_fixture(path: &std::path::Path, service: bool) {
    use windows_sys::core::w;
    let file = super::files::repair_handle(path, &std::fs::read(path).unwrap()).unwrap();
    let mut sd = null_mut();
    let text = if service {
        w!("D:AI(A;ID;FR;;;LS)(A;ID;FA;;;SY)(A;ID;FA;;;BA)(A;ID;FA;;;OW)")
    } else {
        w!("D:AI(A;ID;FA;;;SY)(A;ID;FA;;;BA)(A;ID;FA;;;OW)")
    };
    unsafe {
        assert_ne!(
            ConvertStringSecurityDescriptorToSecurityDescriptorW(text, 1, &mut sd, null_mut()),
            0
        );
        let ok = SetKernelObjectSecurity(file.as_raw_handle(), DACL_SECURITY_INFORMATION, sd);
        LocalFree(sd);
        assert_ne!(ok, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apo::{Apo, CONFIG, PROFILE};
    use crate::mix::Mix;
    use std::{fs, path::Path};

    fn entries(path: &Path) -> Vec<Vec<u8>> {
        let mut sd = Descriptor::read(&File::open(path).unwrap()).unwrap();
        let acl = sd.acl().unwrap();
        unsafe {
            (0..(*acl).AceCount)
                .map(|i| {
                    let mut entry = null_mut();
                    assert_ne!(GetAce(acl, i.into(), &mut entry), 0);
                    std::slice::from_raw_parts(
                        entry.cast::<u8>(),
                        (*entry.cast::<ACE_HEADER>()).AceSize.into(),
                    )
                    .to_vec()
                })
                .collect()
        }
    }

    #[test]
    fn profile_repair_starts_in_bypass_and_grants_only_service_read() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let path = dir.join(PROFILE);
        let config = dir.join(CONFIG);
        fs::write(&config, b"# synthetic").unwrap();
        let mut link = Apo::connect(dir, Mix::default().tone(1)).unwrap();
        restricted_fixture(&path, false);
        let original = entries(&path);
        let old_config = (entries(&config), fs::read(&config).unwrap());
        assert!(
            link.missing_reader(),
            "{original:?} protected={:?}",
            Descriptor::read(&File::open(&path).unwrap())
                .unwrap()
                .protected()
        );
        link.repair_reader().unwrap();
        let repaired = entries(&path);
        assert_eq!(repaired.len(), original.len() + 1);
        assert!(original.iter().all(|ace| repaired.contains(ace)));
        let added = repaired.iter().find(|ace| !original.contains(ace)).unwrap();
        assert_eq!(added[0], 0);
        assert_eq!(
            u32::from_le_bytes(added[4..8].try_into().unwrap()),
            FILE_GENERIC_READ
        );
        assert_eq!(&added[8..], &[1, 1, 0, 0, 0, 0, 0, 5, 19, 0, 0, 0]);
        assert!(!link.missing_reader());
        assert!(link.verify_bypass().is_ok());
        for bass in [1, 24, 0, 6] {
            link.apply(Mix {
                bass,
                ..Mix::default()
            })
            .unwrap();
            assert_eq!(entries(&path), repaired);
        }
        link.bypass().unwrap();
        assert_eq!(entries(&path), repaired);
        assert_eq!((entries(&config), fs::read(config).unwrap()), old_config);
    }

    #[test]
    fn inherited_service_read_survives_external_staging() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let path = dir.join(PROFILE);
        fs::write(dir.join(CONFIG), b"# synthetic").unwrap();
        let mut link = Apo::connect(dir, Mix::default()).unwrap();
        restricted_fixture(&path, true);
        let expected = entries(&path);
        assert!(!link.missing_reader());
        for bass in [24, 0, 5] {
            link.apply(Mix {
                bass,
                ..Mix::default()
            })
            .unwrap();
            assert_eq!(entries(&path), expected);
        }
    }
}
