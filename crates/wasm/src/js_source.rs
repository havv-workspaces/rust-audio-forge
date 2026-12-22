//! `Read + Seek` over a JavaScript `read(offset, len)` function, so a file is never loaded whole.
//! symphonia wants a `Send + Sync` source and a JS value is neither: the function stays in a
//! thread-local and the source holds only its key.

use js_sys::{Function, Uint8Array};
use std::cell::RefCell;
use std::collections::HashMap;
use std::io::{Error, ErrorKind, Read, Result, Seek, SeekFrom};
use symphonia::core::io::MediaSource;
use wasm_bindgen::{JsCast, JsValue};

thread_local! {
    static READERS: RefCell<(u32, HashMap<u32, Function>)> = RefCell::new((0, HashMap::new()));
}

pub(crate) struct JsSource {
    key: u32,
    size: u64,
    pos: u64,
}

impl JsSource {
    pub(crate) fn new(size: f64, read: Function) -> Self {
        let key = READERS.with_borrow_mut(|(next, map)| {
            *next = next.wrapping_add(1);
            map.insert(*next, read);
            *next
        });
        // `as` saturates and maps NaN to 0
        JsSource {
            key,
            size: size as u64,
            pos: 0,
        }
    }
}

impl Drop for JsSource {
    fn drop(&mut self) {
        READERS.with_borrow_mut(|(_, map)| map.remove(&self.key));
    }
}

impl Read for JsSource {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let want = (self.size.saturating_sub(self.pos)).min(buf.len() as u64);
        if want == 0 {
            return Ok(0);
        }
        let read = READERS.with_borrow(|(_, map)| map.get(&self.key).cloned());
        let failed = || Error::other("read failed");
        let chunk: Uint8Array = read
            .ok_or_else(failed)?
            .call2(
                &JsValue::NULL,
                &(self.pos as f64).into(),
                &(want as f64).into(),
            )
            .map_err(|_| failed())?
            .dyn_into()
            .map_err(|_| failed())?;
        let n = (chunk.length() as usize).min(want as usize);
        let out = buf.get_mut(..n).ok_or_else(failed)?;
        chunk.subarray(0, n as u32).copy_to(out);
        self.pos = self.pos.saturating_add(n as u64);
        Ok(n)
    }
}

impl Seek for JsSource {
    fn seek(&mut self, to: SeekFrom) -> Result<u64> {
        let target = match to {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(d) => self.size.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos =
            target.ok_or_else(|| Error::new(ErrorKind::InvalidInput, "seek out of range"))?;
        Ok(self.pos)
    }
}

impl MediaSource for JsSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.size)
    }
}
