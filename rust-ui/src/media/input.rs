// SPDX-License-Identifier: GPL-3.0-or-later
use std::ffi::CStr;
#[cfg(unix)]
use std::{
    fs::File,
    io::{self, Seek, Write},
    os::fd::FromRawFd,
};

// Never let a playlist or reference supplied by a sender become a URL or
// filesystem request. Select the local demuxer from the bytes, not the name.
pub(crate) fn container(data: &[u8]) -> Option<&'static CStr> {
    match data {
        d if d.starts_with(b"RIFF") && d.get(8..12) == Some(b"WAVE") => Some(c"wav"),
        d if d.starts_with(b"OggS") => Some(c"ogg"),
        d if d.starts_with(b"fLaC") => Some(c"flac"),
        d if d.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) => Some(c"matroska"),
        d if d.get(4..8) == Some(b"ftyp") => Some(c"mov"),
        [0xff, b, ..] if b & 0xf6 == 0xf0 => Some(c"aac"),
        [0xff, b, ..] if b & 0xe0 == 0xe0 => Some(c"mp3"),
        d if d.starts_with(b"ID3") => Some(c"mp3"),
        _ => None,
    }
}

// A seekable input is important for M4A files with a trailing moov atom.
// Neither playback nor transcription writes decrypted audio to a disk path.
#[cfg(unix)]
pub(crate) fn memory_file(data: &[u8]) -> io::Result<File> {
    // SAFETY: memfd_create returns a new owned fd or -1.
    let fd = unsafe { libc::memfd_create(c"tmtx-media".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: transfer ownership of the new descriptor exactly once.
    let mut file = unsafe { File::from_raw_fd(fd) };
    file.write_all(data)?;
    file.rewind()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_known_media_containers() {
        assert_eq!(container(b"RIFF....WAVE"), Some(c"wav"));
        assert_eq!(container(b"....ftyp"), Some(c"mov"));
        assert_eq!(container(b"\x1a\x45\xdf\xa3"), Some(c"matroska"));
        assert_eq!(container(b"#EXTM3U\nhttps://example.org/a"), None);
        assert_eq!(container(b"file:///tmp/file.mp3"), None);
    }
}
