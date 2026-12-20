//! Premultiplied BGRA backing bitmap for a desktop window with per-pixel alpha.
use anyhow::{Result, bail};
use std::{io::Error, mem::size_of, ptr, slice};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

pub struct LayeredSurface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u32,
    width: u32,
    height: u32,
}
impl LayeredSurface {
    pub fn new(width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 {
            bail!("Invalid layered surface size");
        }
        let width_i32: i32 = width.try_into()?;
        let height_i32: i32 = height.try_into()?;
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width_i32,
                biHeight: -height_i32,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(ptr::null_mut());
            if dc.is_null() {
                return Err(Error::last_os_error().into());
            }
            let mut pixels = ptr::null_mut();
            let bitmap =
                CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut pixels, ptr::null_mut(), 0);
            if bitmap.is_null() || pixels.is_null() {
                DeleteDC(dc);
                return Err(Error::last_os_error().into());
            }
            let previous = SelectObject(dc, bitmap);
            if previous.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(Error::last_os_error().into());
            }
            Ok(Self {
                dc,
                bitmap,
                previous,
                pixels: pixels.cast(),
                width,
                height,
            })
        }
    }
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub fn present(
        &mut self,
        hwnd: HWND,
        frame: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
        transparency: i32,
    ) -> Result<()> {
        if self.size() != (frame.width(), frame.height()) {
            bail!("Layered surface size mismatch");
        }
        let dest = unsafe { slice::from_raw_parts_mut(self.pixels, frame.as_slice().len()) };
        for (out, pixel) in dest.iter_mut().zip(frame.as_slice()) {
            *out = premultiplied_bgra(pixel.r, pixel.g, pixel.b, pixel.a);
        }
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (((100 - transparency.clamp(0, 100)) * 255 + 50) / 100) as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let size = SIZE {
            cx: self.width as i32,
            cy: self.height as i32,
        };
        let source = POINT { x: 0, y: 0 };
        if unsafe {
            UpdateLayeredWindow(
                hwnd,
                ptr::null_mut(),
                ptr::null(),
                &size,
                self.dc,
                &source,
                0,
                &blend,
                ULW_ALPHA,
            )
        } == 0
        {
            return Err(Error::last_os_error().into());
        }
        Ok(())
    }
}
impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
fn premultiplied_bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let premultiply = |c: u8| (c as u32 * a as u32 + 127) / 255;
    ((a as u32) << 24) | (premultiply(r) << 16) | (premultiply(g) << 8) | premultiply(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edge_pixels_are_premultiplied_for_windows_composition() {
        assert_eq!(premultiplied_bgra(200, 100, 50, 128), 0x80643219);
        assert_eq!(premultiplied_bgra(255, 255, 255, 0), 0);
        assert_eq!(premultiplied_bgra(1, 2, 3, 255), 0xff010203);
    }
}
