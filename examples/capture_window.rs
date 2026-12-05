use std::ffi::c_void;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextW, IsWindowVisible, SetForegroundWindow,
};

unsafe extern "system" fn find_window(hwnd: HWND, lparam: LPARAM) -> i32 {
    let mut title = [0u16; 256];
    let length = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
    if length > 0 && unsafe { IsWindowVisible(hwnd) } != 0 {
        let text = String::from_utf16_lossy(&title[..length as usize]);
        if text.contains("Swiftleaf") {
            // The callback parameter carries a pointer to the caller's HWND slot;
            // EnumWindows invokes this synchronously on the same thread.
            unsafe { *(lparam as *mut HWND) = hwnd };
            return 0;
        }
    }
    1
}

fn main() {
    let output = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("usage: capture_window <output.png>"),
    );
    let mut hwnd: HWND = std::ptr::null_mut();
    unsafe {
        EnumWindows(Some(find_window), &mut hwnd as *mut HWND as LPARAM);
    }
    assert!(!hwnd.is_null(), "no visible Swiftleaf window found");

    let mut rect = RECT::default();
    unsafe {
        GetWindowRect(hwnd, &mut rect);
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    assert!(width > 0 && height > 0, "window has invalid bounds");
    unsafe { SetForegroundWindow(hwnd) };

    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let bitmap = CreateCompatibleBitmap(dc, width, height);
        let previous = SelectObject(dc, bitmap as _);
        let screen = GetDC(std::ptr::null_mut());
        BitBlt(
            dc, 0, 0, width, height, screen, rect.left, rect.top, SRCCOPY,
        );
        ReleaseDC(std::ptr::null_mut(), screen);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = width;
        info.bmiHeader.biHeight = height;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut bgra = vec![0u8; width as usize * height as usize * 4];
        GetDIBits(
            dc,
            bitmap,
            0,
            height as u32,
            bgra.as_mut_ptr().cast::<c_void>(),
            &mut info,
            DIB_RGB_COLORS,
        );
        SelectObject(dc, previous);
        DeleteObject(bitmap as _);
        DeleteDC(dc);

        let mut rgba = vec![0u8; bgra.len()];
        for y in 0..height as usize {
            for x in 0..width as usize {
                let src = ((height as usize - 1 - y) * width as usize + x) * 4;
                let dst = (y * width as usize + x) * 4;
                rgba[dst] = bgra[src + 2];
                rgba[dst + 1] = bgra[src + 1];
                rgba[dst + 2] = bgra[src];
                rgba[dst + 3] = bgra[src + 3];
            }
        }
        image::save_buffer(
            &output,
            &rgba,
            width as u32,
            height as u32,
            image::ExtendedColorType::Rgba8,
        )
        .expect("save screenshot");
    }
    println!("wrote {}", output.display());
}
