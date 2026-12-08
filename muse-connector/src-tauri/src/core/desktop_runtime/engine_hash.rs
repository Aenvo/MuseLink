//! Stream SHA-256 through Windows CNG without changing the pinned file handle.
use std::io::{self, Read};
use std::ptr;
use windows_sys::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE, BCRYPT_SHA256_ALGORITHM, BCryptCloseAlgorithmProvider,
    BCryptCreateHash, BCryptDestroyHash, BCryptFinishHash, BCryptHashData,
    BCryptOpenAlgorithmProvider,
};

struct Context {
    algorithm: BCRYPT_ALG_HANDLE,
    hash: BCRYPT_HASH_HANDLE,
}

impl Drop for Context {
    fn drop(&mut self) {
        unsafe {
            if !self.hash.is_null() {
                BCryptDestroyHash(self.hash);
            }
            if !self.algorithm.is_null() {
                BCryptCloseAlgorithmProvider(self.algorithm, 0);
            }
        }
    }
}

fn checked(status: i32) -> io::Result<()> {
    if status >= 0 {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "desktop engine SHA-256 failed: {:#010x}",
            status as u32
        )))
    }
}

pub(super) fn sha256(mut source: impl Read) -> io::Result<[u8; 32]> {
    let mut context = Context {
        algorithm: ptr::null_mut(),
        hash: ptr::null_mut(),
    };
    checked(unsafe {
        BCryptOpenAlgorithmProvider(
            &mut context.algorithm,
            BCRYPT_SHA256_ALGORITHM,
            ptr::null(),
            0,
        )
    })?;
    // Windows 7+ owns this allocation until BCryptDestroyHash. No writable
    // copy of the executable is created, and any CNG failure rejects launch.
    checked(unsafe {
        BCryptCreateHash(
            context.algorithm,
            &mut context.hash,
            ptr::null_mut(),
            0,
            ptr::null(),
            0,
            0,
        )
    })?;
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = source.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        checked(unsafe { BCryptHashData(context.hash, buffer.as_ptr(), read as u32, 0) })?;
    }
    let mut digest = [0; 32];
    checked(unsafe {
        BCryptFinishHash(context.hash, digest.as_mut_ptr(), digest.len() as u32, 0)
    })?;
    Ok(digest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn native_sha256_matches_known_vectors_and_stream_boundaries() {
        for data in [
            Vec::new(),
            b"abc".to_vec(),
            vec![0x5a; 65536],
            vec![0x5a; 131073],
        ] {
            assert_eq!(
                sha256(data.as_slice()).unwrap().as_slice(),
                Sha256::digest(&data).as_slice()
            );
        }
        assert!(checked(-1).is_err());
    }

    #[test]
    fn pinned_file_validation_still_rejects_a_different_digest() {
        let home = tempfile::tempdir().unwrap();
        let path = home.path().join("fixture");
        std::fs::write(&path, b"abc").unwrap();
        let file = super::super::open_verified(
            &path,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        )
        .unwrap();
        assert!(std::fs::write(&path, b"changed").is_err());
        assert!(super::super::open_verified(&path, &"0".repeat(64)).is_err());
        drop(file);
    }
}
