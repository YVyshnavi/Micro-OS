#![no_std]
#![no_main]

use core::panic::PanicInfo;

#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    loop {}
}

// ==========================================
// 1. UEFI HARDWARE PROTOCOLS & DEFINITIONS
// ==========================================

#[repr(C)]
pub struct EfiGuid {
    pub a: u32,
    pub b: u16,
    pub c: u16,
    pub d: [u8; 8],
}

const GOP_GUID: EfiGuid = EfiGuid {
    a: 0x9042a9de,
    b: 0x23dc,
    c: 0x4a38,
    d: [0x96, 0xfb, 0x7a, 0xde, 0xd0, 0x80, 0x51, 0x6a],
};

const POINTER_GUID: EfiGuid = EfiGuid {
    a: 0x31878c87,
    b: 0x0b74,
    c: 0x4daf,
    d: [0xb8, 0x1e, 0x36, 0xb0, 0x46, 0x6e, 0x27, 0x98],
};

const ABSOLUTE_POINTER_GUID: EfiGuid = EfiGuid {
    a: 0x8D59D32B,
    b: 0xC655,
    c: 0x4AE9,
    d: [0x9B, 0x15, 0xF2, 0x59, 0x04, 0x99, 0x2A, 0x43],
};

#[inline(always)]
unsafe fn inb(port: u16) -> u8 {
    let value: u8;
    unsafe {
        core::arch::asm!("in al, dx", in("dx") port, out("al") value, options(nomem, nostack, preserves_flags));
    }
    value
}

#[inline(always)]
unsafe fn outb(port: u16, value: u8) {
    unsafe {
        core::arch::asm!("out dx, al", in("dx") port, in("al") value, options(nomem, nostack, preserves_flags));
    }
}

pub struct Ps2Mouse {
    buf: [u8; 3],
    idx: usize,
}

impl Ps2Mouse {
    pub const fn new() -> Self {
        Self {
            buf: [0; 3],
            idx: 0,
        }
    }

    pub unsafe fn init(&mut self) {
        unsafe {
            // Wait for controller input buffer empty
            self.wait_write();
            // Enable Auxiliary Device (Mouse)
            outb(0x64, 0xA8);

            // Read Command Byte
            self.wait_write();
            outb(0x64, 0x20);
            self.wait_read();
            let mut status = inb(0x60);

            // Enable mouse interrupt / clock (bit 1 = 1, bit 5 = 0)
            status |= 0x02;
            status &= !0x20;

            self.wait_write();
            outb(0x64, 0x60);
            self.wait_write();
            outb(0x60, status);

            // Set default mouse settings
            self.write_mouse(0xF6);
            let _ = self.read_data();

            // Enable mouse data streaming
            self.write_mouse(0xF4);
            let _ = self.read_data();
        }
    }

    unsafe fn wait_write(&self) {
        unsafe {
            for _ in 0..100_000 {
                if (inb(0x64) & 0x02) == 0 {
                    return;
                }
            }
        }
    }

    unsafe fn wait_read(&self) {
        unsafe {
            for _ in 0..100_000 {
                if (inb(0x64) & 0x01) != 0 {
                    return;
                }
            }
        }
    }

    unsafe fn write_mouse(&self, val: u8) {
        unsafe {
            self.wait_write();
            outb(0x64, 0xD4);
            self.wait_write();
            outb(0x60, val);
        }
    }

    unsafe fn read_data(&self) -> u8 {
        unsafe {
            self.wait_read();
            inb(0x60)
        }
    }

    pub unsafe fn poll(&mut self) -> Option<(i32, i32, bool)> {
        unsafe {
            // Check if output buffer has mouse data (bit 0 = full, bit 5 = mouse data)
            while (inb(0x64) & 0x21) == 0x21 {
                let b = inb(0x60);
                if self.idx == 0 && (b & 0x08) == 0 {
                    // Out of sync packet, discard
                    continue;
                }
                self.buf[self.idx] = b;
                self.idx += 1;

                if self.idx == 3 {
                    self.idx = 0;
                    let flags = self.buf[0];
                    let raw_x = self.buf[1];
                    let raw_y = self.buf[2];

                    let dx = if (flags & 0x10) != 0 {
                        (raw_x as i32) - 256
                    } else {
                        raw_x as i32
                    };

                    let dy = if (flags & 0x20) != 0 {
                        (raw_y as i32) - 256
                    } else {
                        raw_y as i32
                    };

                    let left_click = (flags & 0x01) != 0;
                    return Some((dx, -dy, left_click));
                }
            }
            None
        }
    }
}

#[repr(C)]
pub struct EfiAbsolutePointerMode {
    pub absolute_min_x: u64,
    pub absolute_min_y: u64,
    pub absolute_min_z: u64,
    pub absolute_max_x: u64,
    pub absolute_max_y: u64,
    pub absolute_max_z: u64,
    pub attributes: u32,
}

#[repr(C)]
pub struct EfiAbsolutePointerState {
    pub current_x: u64,
    pub current_y: u64,
    pub current_z: u64,
    pub active_buttons: u32,
}

#[repr(C)]
pub struct EfiAbsolutePointerProtocol {
    pub reset: extern "efiapi" fn(*mut EfiAbsolutePointerProtocol, bool) -> usize,
    pub get_state: extern "efiapi" fn(*mut EfiAbsolutePointerProtocol, *mut EfiAbsolutePointerState) -> usize,
    pub wait_for_input: usize,
    pub mode: *mut EfiAbsolutePointerMode,
}

#[repr(C)]
pub struct GopModeInfo {
    pub version: u32,
    pub horizontal_resolution: u32,
    pub vertical_resolution: u32,
    pub pixel_format: u32,
    pub red_mask: u32,
    pub green_mask: u32,
    pub blue_mask: u32,
    pub reserved_mask: u32,
    pub pixels_per_scan_line: u32,
}

#[repr(C)]
pub struct GopMode {
    pub max_mode: u32,
    pub mode: u32,
    pub info: *mut GopModeInfo,
    pub size_of_info: usize,
    pub frame_buffer_base: u64,
    pub frame_buffer_size: usize,
}

#[repr(C)]
pub struct GraphicsOutputProtocol {
    pub query_mode: extern "efiapi" fn(
        this: *mut GraphicsOutputProtocol,
        mode_number: u32,
        size_of_info: *mut usize,
        info: *mut *mut GopModeInfo,
    ) -> usize,
    pub set_mode: extern "efiapi" fn(
        this: *mut GraphicsOutputProtocol,
        mode_number: u32,
    ) -> usize,
    pub blt: usize,
    pub mode: *mut GopMode,
}

#[repr(C)]
pub struct EfiSimplePointerState {
    pub relative_movement_x: i32,
    pub relative_movement_y: i32,
    pub relative_movement_z: i32,
    pub left_button: bool,
    pub right_button: bool,
}

#[repr(C)]
pub struct EfiSimplePointerProtocol {
    pub reset: extern "efiapi" fn(*mut EfiSimplePointerProtocol, bool) -> usize,
    pub get_state: extern "efiapi" fn(*mut EfiSimplePointerProtocol, *mut EfiSimplePointerState) -> usize,
    pub wait_for_input: usize,
    pub mode: usize,
}

#[repr(C)]
pub struct InputKey {
    pub scan_code: u16,
    pub unicode_char: u16,
}

#[repr(C)]
pub struct SimpleTextInput {
    reset: usize,
    read_key_stroke: extern "efiapi" fn(*mut SimpleTextInput, *mut InputKey) -> usize,
    wait_for_key: usize,
}

#[repr(C)]
pub struct BootServices {
    pub header: [u64; 3],
    pub r0: [usize; 36],
    pub locate_handle_buffer: usize,
    pub locate_protocol: extern "efiapi" fn(
        protocol: *const EfiGuid,
        registration: usize,
        interface: *mut usize,
    ) -> usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct EfiTime {
    pub year: u16,        // 1900 – 9999
    pub month: u8,        // 1 – 12
    pub day: u8,          // 1 – 31
    pub hour: u8,         // 0 – 23
    pub minute: u8,       // 0 – 59
    pub second: u8,       // 0 – 59
    pub pad1: u8,
    pub nanosecond: u32,
    pub time_zone: i16,   // -1440 to 1440 or 2047
    pub daylight: u8,
    pub pad2: u8,
}

#[repr(C)]
pub struct RuntimeServices {
    pub header: [u64; 3],
    pub get_time: extern "efiapi" fn(time: *mut EfiTime, capabilities: usize) -> usize,
    pub set_time: usize,
    pub get_wakeup_time: usize,
    pub set_wakeup_time: usize,
    pub set_virtual_address_map: usize,
    pub convert_pointer: usize,
    pub get_variable: usize,
    pub get_next_variable_name: usize,
    pub set_variable: usize,
    pub get_next_high_monotonic_count: usize,
    pub reset_system: usize,
}

#[repr(C)]
pub struct SystemTable {
    pub header: [u64; 3],
    pub firmware_vendor: usize,
    pub firmware_revision: u32,
    pub _pad: u32,
    pub console_in_handle: usize,
    pub con_in: *mut SimpleTextInput,
    pub console_out_handle: usize,
    pub con_out: usize,
    pub standard_error_handle: usize,
    pub std_err: usize,
    pub runtime_services: *mut RuntimeServices,
    pub boot_services: *mut BootServices,
}

// ==========================================
// 2. DISPLAY DRIVER & FULL ASCII FONT
// ==========================================

pub struct Display {
    pub fb: *mut u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
}

impl Display {
    pub fn pixel(&self, x: u32, y: u32, color: u32) {
        if x < self.width && y < self.height {
            unsafe {
                *self.fb.add((y * self.stride + x) as usize) = color;
            }
        }
    }

    pub fn get_pixel(&self, x: u32, y: u32) -> u32 {
        if x < self.width && y < self.height {
            unsafe {
                *self.fb.add((y * self.stride + x) as usize)
            }
        } else {
            0
        }
    }

    pub fn fill(&self, x: u32, y: u32, w: u32, h: u32, color: u32) {
        let x_end = if x + w > self.width { self.width } else { x + w };
        let y_end = if y + h > self.height { self.height } else { y + h };
        for row in y..y_end {
            for col in x..x_end {
                self.pixel(col, row, color);
            }
        }
    }

    pub fn round_card(&self, x: u32, y: u32, w: u32, h: u32, color: u32, highlight: u32) {
        self.fill(x + 2, y + 2, w, h, 0x00050810);
        self.fill(x, y, w, h, color);
        self.fill(x + 1, y, w - 2, 1, highlight);
        self.fill(x, y + 1, 1, h - 2, highlight);
    }
}

// Auto-generated High-Clarity 8x16 Bitmap Font (Lucida Console Bold)
pub const FONT_8X16: [[u8; 16]; 95] = [
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' ' (ASCII 32)
    [0x00, 0x00, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00], // '!' (ASCII 33)
    [0x00, 0x36, 0x36, 0x36, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '"' (ASCII 34)
    [0x00, 0x00, 0x1E, 0x1E, 0x1E, 0x7F, 0x3C, 0x3C, 0xFF, 0x78, 0x78, 0x78, 0x00, 0x00, 0x00, 0x00], // '#' (ASCII 35)
    [0x00, 0x18, 0x3E, 0x78, 0x78, 0x78, 0x38, 0x1C, 0x1E, 0x1E, 0x1E, 0x7C, 0x18, 0x00, 0x00, 0x00], // '$' (ASCII 36)
    [0x00, 0x00, 0x71, 0xDB, 0xDE, 0xDE, 0x7C, 0x1F, 0x3D, 0x3D, 0x6D, 0xC7, 0x00, 0x00, 0x00, 0x00], // '%' (ASCII 37)
    [0x00, 0x00, 0x1C, 0x36, 0x36, 0x3C, 0x38, 0xF9, 0xCD, 0xCF, 0xE7, 0x7F, 0x00, 0x00, 0x00, 0x00], // '&' (ASCII 38)
    [0x00, 0x18, 0x18, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // ' ' (ASCII 39)
    [0x00, 0x07, 0x0E, 0x18, 0x18, 0x30, 0x30, 0x30, 0x30, 0x30, 0x18, 0x18, 0x0E, 0x07, 0x00, 0x00], // '(' (ASCII 40)
    [0x00, 0x70, 0x38, 0x0C, 0x0C, 0x06, 0x06, 0x06, 0x06, 0x06, 0x0C, 0x0C, 0x38, 0x70, 0x00, 0x00], // ')' (ASCII 41)
    [0x00, 0x00, 0x18, 0x18, 0x77, 0x3C, 0x3E, 0x36, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '*' (ASCII 42)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x18, 0x18, 0x18, 0xFF, 0x18, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00], // '+' (ASCII 43)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1C, 0x1C, 0x0C, 0x18, 0x00, 0x00], // ',' (ASCII 44)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7F, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '-' (ASCII 45)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x38, 0x38, 0x00, 0x00, 0x00, 0x00], // '.' (ASCII 46)
    [0x00, 0x01, 0x03, 0x03, 0x06, 0x06, 0x0C, 0x1C, 0x18, 0x30, 0x30, 0x60, 0x60, 0xC0, 0x00, 0x00], // '/' (ASCII 47)
    [0x00, 0x00, 0x1C, 0x36, 0x63, 0x63, 0x63, 0x63, 0x63, 0x63, 0x36, 0x1C, 0x00, 0x00, 0x00, 0x00], // '0' (ASCII 48)
    [0x00, 0x00, 0x18, 0xF8, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0xFF, 0x00, 0x00, 0x00, 0x00], // '1' (ASCII 49)
    [0x00, 0x00, 0x7C, 0x06, 0x06, 0x06, 0x0C, 0x0C, 0x18, 0x30, 0x60, 0x7E, 0x00, 0x00, 0x00, 0x00], // '2' (ASCII 50)
    [0x00, 0x00, 0x7C, 0x06, 0x06, 0x0C, 0x38, 0x0C, 0x06, 0x06, 0x0C, 0x7C, 0x00, 0x00, 0x00, 0x00], // '3' (ASCII 51)
    [0x00, 0x00, 0x0C, 0x1C, 0x3C, 0x3C, 0x6C, 0xCC, 0xFE, 0x0C, 0x0C, 0x0C, 0x00, 0x00, 0x00, 0x00], // '4' (ASCII 52)
    [0x00, 0x00, 0x3E, 0x30, 0x30, 0x30, 0x3C, 0x06, 0x06, 0x06, 0x06, 0x3C, 0x00, 0x00, 0x00, 0x00], // '5' (ASCII 53)
    [0x00, 0x00, 0x1E, 0x30, 0x60, 0x60, 0x7E, 0x73, 0x63, 0x63, 0x33, 0x1E, 0x00, 0x00, 0x00, 0x00], // '6' (ASCII 54)
    [0x00, 0x00, 0x7F, 0x03, 0x06, 0x06, 0x0C, 0x18, 0x18, 0x18, 0x30, 0x30, 0x00, 0x00, 0x00, 0x00], // '7' (ASCII 55)
    [0x00, 0x00, 0x3E, 0x63, 0x63, 0x76, 0x3C, 0x36, 0x63, 0x63, 0x67, 0x3E, 0x00, 0x00, 0x00, 0x00], // '8' (ASCII 56)
    [0x00, 0x00, 0x3C, 0x66, 0x63, 0x63, 0x67, 0x3F, 0x03, 0x03, 0x06, 0x3C, 0x00, 0x00, 0x00, 0x00], // '9' (ASCII 57)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x1C, 0x1C, 0x00, 0x00, 0x00, 0x1C, 0x1C, 0x00, 0x00, 0x00, 0x00], // ':' (ASCII 58)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x38, 0x38, 0x00, 0x00, 0x00, 0x38, 0x38, 0x18, 0x30, 0x00, 0x00], // ';' (ASCII 59)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x0E, 0x18, 0x70, 0x18, 0x0E, 0x03, 0x00, 0x00, 0x00, 0x00], // '<' (ASCII 60)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7F, 0x00, 0x00, 0x7F, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '=' (ASCII 61)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x60, 0x38, 0x0C, 0x07, 0x0C, 0x38, 0x60, 0x00, 0x00, 0x00, 0x00], // '>' (ASCII 62)
    [0x00, 0x00, 0x7E, 0x63, 0x03, 0x06, 0x0C, 0x18, 0x18, 0x00, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00], // '?' (ASCII 63)
    [0x00, 0x00, 0x3E, 0x73, 0x7F, 0xDB, 0xF3, 0xF7, 0xF7, 0xFF, 0x66, 0x3E, 0x00, 0x00, 0x00, 0x00], // '@' (ASCII 64)
    [0x00, 0x00, 0x00, 0x1C, 0x1C, 0x1C, 0x36, 0x36, 0x63, 0x7F, 0x63, 0xC1, 0x00, 0x00, 0x00, 0x00], // 'A' (ASCII 65)
    [0x00, 0x00, 0x00, 0x7E, 0x63, 0x63, 0x67, 0x7E, 0x63, 0x63, 0x63, 0x7E, 0x00, 0x00, 0x00, 0x00], // 'B' (ASCII 66)
    [0x00, 0x00, 0x00, 0x3F, 0x60, 0xC0, 0xC0, 0xC0, 0xC0, 0xC0, 0x60, 0x3F, 0x00, 0x00, 0x00, 0x00], // 'C' (ASCII 67)
    [0x00, 0x00, 0x00, 0x7C, 0x66, 0x63, 0x63, 0x63, 0x63, 0x63, 0x66, 0x7C, 0x00, 0x00, 0x00, 0x00], // 'D' (ASCII 68)
    [0x00, 0x00, 0x00, 0x7F, 0x60, 0x60, 0x60, 0x7E, 0x60, 0x60, 0x60, 0x7F, 0x00, 0x00, 0x00, 0x00], // 'E' (ASCII 69)
    [0x00, 0x00, 0x00, 0x7F, 0x60, 0x60, 0x60, 0x7E, 0x60, 0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x00], // 'F' (ASCII 70)
    [0x00, 0x00, 0x00, 0x3F, 0x70, 0xE0, 0xC0, 0xC0, 0xCF, 0xE3, 0x63, 0x3F, 0x00, 0x00, 0x00, 0x00], // 'G' (ASCII 71)
    [0x00, 0x00, 0x00, 0x63, 0x63, 0x63, 0x63, 0x7F, 0x63, 0x63, 0x63, 0x63, 0x00, 0x00, 0x00, 0x00], // 'H' (ASCII 72)
    [0x00, 0x00, 0x00, 0x7E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x7E, 0x00, 0x00, 0x00, 0x00], // 'I' (ASCII 73)
    [0x00, 0x00, 0x00, 0x3E, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x06, 0x7C, 0x00, 0x00, 0x00, 0x00], // 'J' (ASCII 74)
    [0x00, 0x00, 0x00, 0x63, 0x66, 0x6C, 0x78, 0x78, 0x7C, 0x6E, 0x67, 0x63, 0x00, 0x00, 0x00, 0x00], // 'K' (ASCII 75)
    [0x00, 0x00, 0x00, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x7F, 0x00, 0x00, 0x00, 0x00], // 'L' (ASCII 76)
    [0x00, 0x00, 0x00, 0xE7, 0xE7, 0xE7, 0xFF, 0xFF, 0xFF, 0xDB, 0xC3, 0xC3, 0x00, 0x00, 0x00, 0x00], // 'M' (ASCII 77)
    [0x00, 0x00, 0x00, 0x63, 0x73, 0x73, 0x7B, 0x7B, 0x6F, 0x6F, 0x67, 0x63, 0x00, 0x00, 0x00, 0x00], // 'N' (ASCII 78)
    [0x00, 0x00, 0x00, 0x3C, 0x66, 0xC3, 0xC3, 0xC3, 0xC3, 0xC3, 0x66, 0x3C, 0x00, 0x00, 0x00, 0x00], // 'O' (ASCII 79)
    [0x00, 0x00, 0x00, 0x7E, 0x63, 0x63, 0x63, 0x67, 0x7C, 0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x00], // 'P' (ASCII 80)
    [0x00, 0x00, 0x00, 0x3C, 0x66, 0xC3, 0xC3, 0xC3, 0xC3, 0xC3, 0x66, 0x3C, 0x07, 0x03, 0x00, 0x00], // 'Q' (ASCII 81)
    [0x00, 0x00, 0x00, 0x7C, 0x66, 0x66, 0x66, 0x7C, 0x6C, 0x6E, 0x66, 0x63, 0x00, 0x00, 0x00, 0x00], // 'R' (ASCII 82)
    [0x00, 0x00, 0x00, 0x3F, 0x60, 0x60, 0x70, 0x1C, 0x07, 0x03, 0x03, 0x7E, 0x00, 0x00, 0x00, 0x00], // 'S' (ASCII 83)
    [0x00, 0x00, 0x00, 0xFF, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00], // 'T' (ASCII 84)
    [0x00, 0x00, 0x00, 0x63, 0x63, 0x63, 0x63, 0x63, 0x63, 0x63, 0x63, 0x3E, 0x00, 0x00, 0x00, 0x00], // 'U' (ASCII 85)
    [0x00, 0x00, 0x00, 0xC1, 0xE3, 0x63, 0x66, 0x76, 0x3E, 0x3C, 0x3C, 0x18, 0x00, 0x00, 0x00, 0x00], // 'V' (ASCII 86)
    [0x00, 0x00, 0x00, 0xC1, 0xC1, 0xDB, 0xDF, 0x7F, 0x7F, 0x77, 0x77, 0x36, 0x00, 0x00, 0x00, 0x00], // 'W' (ASCII 87)
    [0x00, 0x00, 0x00, 0xC1, 0x63, 0x36, 0x1C, 0x1C, 0x1C, 0x36, 0x63, 0xC1, 0x00, 0x00, 0x00, 0x00], // 'X' (ASCII 88)
    [0x00, 0x00, 0x00, 0xC3, 0x66, 0x66, 0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x00, 0x00, 0x00], // 'Y' (ASCII 89)
    [0x00, 0x00, 0x00, 0xFF, 0x03, 0x06, 0x0C, 0x18, 0x30, 0x60, 0xC0, 0xFF, 0x00, 0x00, 0x00, 0x00], // 'Z' (ASCII 90)
    [0x00, 0x1F, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x1F, 0x00, 0x00], // '[' (ASCII 91)
    [0x00, 0xC0, 0x60, 0x60, 0x30, 0x30, 0x18, 0x1C, 0x0C, 0x06, 0x06, 0x03, 0x03, 0x01, 0x00, 0x00], // ' ' (ASCII 92)
    [0x00, 0x7C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x7C, 0x00, 0x00], // ']' (ASCII 93)
    [0x00, 0x00, 0x0C, 0x0C, 0x1C, 0x1E, 0x1E, 0x36, 0x33, 0x63, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '^' (ASCII 94)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x00, 0x00, 0x00], // '_' (ASCII 95)
    [0x00, 0x18, 0x0C, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '`' (ASCII 96)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x3E, 0x06, 0x06, 0x3E, 0x66, 0x66, 0x3F, 0x00, 0x00, 0x00, 0x00], // 'a' (ASCII 97)
    [0x00, 0x60, 0x60, 0x60, 0x60, 0x7E, 0x73, 0x63, 0x63, 0x63, 0x73, 0x7E, 0x00, 0x00, 0x00, 0x00], // 'b' (ASCII 98)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x1F, 0x30, 0x60, 0x60, 0x60, 0x30, 0x1F, 0x00, 0x00, 0x00, 0x00], // 'c' (ASCII 99)
    [0x00, 0x03, 0x03, 0x03, 0x03, 0x3F, 0x67, 0x63, 0x63, 0x63, 0x67, 0x3F, 0x00, 0x00, 0x00, 0x00], // 'd' (ASCII 100)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x3E, 0x33, 0x63, 0x7F, 0x60, 0x60, 0x3F, 0x00, 0x00, 0x00, 0x00], // 'e' (ASCII 101)
    [0x00, 0x1F, 0x30, 0x30, 0x30, 0xFF, 0x30, 0x30, 0x30, 0x30, 0x30, 0x30, 0x00, 0x00, 0x00, 0x00], // 'f' (ASCII 102)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x3F, 0x67, 0x63, 0x63, 0x63, 0x67, 0x3F, 0x03, 0x03, 0x3E, 0x00], // 'g' (ASCII 103)
    [0x00, 0x60, 0x60, 0x60, 0x60, 0x7E, 0x73, 0x63, 0x63, 0x63, 0x63, 0x63, 0x00, 0x00, 0x00, 0x00], // 'h' (ASCII 104)
    [0x00, 0x1C, 0x1C, 0x00, 0x00, 0x7C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x00, 0x00, 0x00, 0x00], // 'i' (ASCII 105)
    [0x00, 0x1C, 0x1C, 0x00, 0x00, 0x7C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x78, 0x00], // 'j' (ASCII 106)
    [0x00, 0x60, 0x60, 0x60, 0x60, 0x66, 0x6C, 0x78, 0x70, 0x78, 0x6C, 0x66, 0x00, 0x00, 0x00, 0x00], // 'k' (ASCII 107)
    [0x00, 0x7C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x00, 0x00, 0x00, 0x00], // 'l' (ASCII 108)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0xFF, 0xDB, 0xDB, 0xDB, 0xDB, 0xDB, 0x00, 0x00, 0x00, 0x00], // 'm' (ASCII 109)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x7E, 0x73, 0x63, 0x63, 0x63, 0x63, 0x63, 0x00, 0x00, 0x00, 0x00], // 'n' (ASCII 110)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x3E, 0x37, 0x63, 0x63, 0x63, 0x37, 0x1E, 0x00, 0x00, 0x00, 0x00], // 'o' (ASCII 111)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x7E, 0x73, 0x63, 0x63, 0x63, 0x73, 0x7E, 0x60, 0x60, 0x60, 0x00], // 'p' (ASCII 112)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x3F, 0x67, 0x63, 0x63, 0x63, 0x67, 0x3F, 0x03, 0x03, 0x03, 0x00], // 'q' (ASCII 113)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x7E, 0x76, 0x60, 0x60, 0x60, 0x60, 0x60, 0x00, 0x00, 0x00, 0x00], // 'r' (ASCII 114)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x3E, 0x60, 0x70, 0x1C, 0x06, 0x06, 0x7C, 0x00, 0x00, 0x00, 0x00], // 's' (ASCII 115)
    [0x00, 0x00, 0x00, 0x30, 0x30, 0xFE, 0x30, 0x30, 0x30, 0x30, 0x30, 0x1E, 0x00, 0x00, 0x00, 0x00], // 't' (ASCII 116)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x63, 0x63, 0x63, 0x63, 0x63, 0x67, 0x3F, 0x00, 0x00, 0x00, 0x00], // 'u' (ASCII 117)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0xC3, 0xC6, 0x66, 0x66, 0x3C, 0x3C, 0x18, 0x00, 0x00, 0x00, 0x00], // 'v' (ASCII 118)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0xC1, 0xD9, 0x7F, 0x7F, 0x7F, 0x36, 0x36, 0x00, 0x00, 0x00, 0x00], // 'w' (ASCII 119)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x63, 0x36, 0x1C, 0x1C, 0x1C, 0x36, 0x63, 0x00, 0x00, 0x00, 0x00], // 'x' (ASCII 120)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0xC1, 0x63, 0x63, 0x36, 0x36, 0x1C, 0x1C, 0x18, 0x38, 0xF0, 0x00], // 'y' (ASCII 121)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x7F, 0x03, 0x06, 0x0C, 0x18, 0x30, 0x7F, 0x00, 0x00, 0x00, 0x00], // 'z' (ASCII 122)
    [0x00, 0x0E, 0x18, 0x18, 0x18, 0x18, 0x18, 0x70, 0x18, 0x18, 0x18, 0x18, 0x18, 0x0E, 0x00, 0x00], // '{' (ASCII 123)
    [0x00, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x00, 0x00], // '|' (ASCII 124)
    [0x00, 0x38, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x07, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0x38, 0x00, 0x00], // '}' (ASCII 125)
    [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x71, 0xDD, 0xC7, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00], // '~' (ASCII 126)
];


// Crisp, High-Definition 8x16 Typography Renderer
fn draw_char(disp: &Display, x: u32, y: u32, c: u8, color: u32) {
    if c < 32 || c > 126 {
        return;
    }
    let glyph = FONT_8X16[(c - 32) as usize];
    for row in 0..16 {
        let byte = glyph[row];
        if byte == 0 {
            continue;
        }
        for col in 0..8 {
            if (byte & (0x80 >> col)) != 0 {
                disp.pixel(x + col as u32, y + row as u32, color);
            }
        }
    }
}

// 8px advance with 16px vertical height
fn draw_text(disp: &Display, mut x: u32, y: u32, text: &str, color: u32) {
    for b in text.bytes() {
        draw_char(disp, x, y, b, color);
        x += 8;
    }
}

// 2x Scaled Crisp Font (16x32) for headers, digital LCD, and big buttons
fn draw_text_large(disp: &Display, mut x: u32, y: u32, text: &str, color: u32) {
    for b in text.bytes() {
        if b < 32 || b > 126 {
            x += 16;
            continue;
        }
        let glyph = FONT_8X16[(b - 32) as usize];
        for row in 0..16 {
            let byte = glyph[row];
            if byte == 0 {
                continue;
            }
            for col in 0..8 {
                if (byte & (0x80 >> col)) != 0 {
                    let px = x + col as u32 * 2;
                    let py = y + row as u32 * 2;
                    disp.fill(px, py, 2, 2, color);
                }
            }
        }
        x += 16;
    }
}

// ==========================================
// 3. REAL WORKING CALCULATOR ENGINE
// ==========================================

#[derive(Clone, Copy)]
pub struct CalculatorState {
    pub display_val: i64,      // Number currently being entered / shown
    pub stored_val: i64,       // First operand
    pub op: u8,                // 0, b'+', b'-', b'*', b'/'
    pub entering_second: bool, // Just pressed operator, starting next number
    pub has_result: bool,
    pub is_error: bool,
}

impl CalculatorState {
    pub fn new() -> Self {
        Self {
            display_val: 0,
            stored_val: 0,
            op: 0,
            entering_second: false,
            has_result: false,
            is_error: false,
        }
    }

    pub fn input_digit(&mut self, digit: u8) {
        if self.is_error || self.has_result {
            self.display_val = digit as i64;
            self.has_result = false;
            self.is_error = false;
            return;
        }
        if self.entering_second {
            self.display_val = digit as i64;
            self.entering_second = false;
        } else {
            if self.display_val.abs() < 100_000_000 {
                self.display_val = self.display_val * 10 + digit as i64;
            }
        }
    }

    pub fn input_op(&mut self, op: u8) {
        if self.is_error {
            return;
        }
        if self.op != 0 && !self.entering_second {
            self.calculate();
        }
        self.stored_val = self.display_val;
        self.op = op;
        self.entering_second = true;
        self.has_result = false;
    }

    pub fn calculate(&mut self) {
        if self.op == 0 || self.is_error {
            return;
        }
        let a = self.stored_val;
        let b = self.display_val;
        let res = match self.op {
            b'+' => a + b,
            b'-' => a - b,
            b'*' => a * b,
            b'/' => {
                if b == 0 {
                    self.is_error = true;
                    self.op = 0;
                    return;
                }
                a / b
            }
            _ => b,
        };
        self.display_val = res;
        self.stored_val = res;
        self.op = 0;
        self.has_result = true;
        self.entering_second = false;
    }

    pub fn backspace(&mut self) {
        if self.is_error || self.has_result {
            self.clear();
        } else if !self.entering_second {
            self.display_val /= 10;
        }
    }

    pub fn clear(&mut self) {
        self.display_val = 0;
        self.stored_val = 0;
        self.op = 0;
        self.entering_second = false;
        self.has_result = false;
        self.is_error = false;
    }
}

fn format_i64(mut val: i64, buf: &mut [u8; 24]) -> usize {
    if val == 0 {
        buf[0] = b'0';
        return 1;
    }
    let is_neg = val < 0;
    if is_neg {
        val = -val;
    }
    let mut temp = [0u8; 24];
    let mut i = 0;
    while val > 0 && i < 24 {
        temp[i] = b'0' + (val % 10) as u8;
        val /= 10;
        i += 1;
    }
    let mut out_idx = 0;
    if is_neg {
        buf[out_idx] = b'-';
        out_idx += 1;
    }
    for k in (0..i).rev() {
        buf[out_idx] = temp[k];
        out_idx += 1;
    }
    out_idx
}

// ==========================================
// 4. INTERACTIVE TERMINAL ENGINE
// ==========================================

const TERM_MAX_LINES: usize = 14;
const TERM_LINE_LEN: usize = 70;

pub struct TerminalEngine {
    pub lines: [[u8; TERM_LINE_LEN]; TERM_MAX_LINES],
    pub colors: [u32; TERM_MAX_LINES],
    pub count: usize,
    pub input_buf: [u8; 48],
    pub input_len: usize,
}

impl TerminalEngine {
    pub fn new() -> Self {
        let mut term = Self {
            lines: [[b' '; TERM_LINE_LEN]; TERM_MAX_LINES],
            colors: [0x00FFFFFF; TERM_MAX_LINES],
            count: 0,
            input_buf: [0; 48],
            input_len: 0,
        };
        term.add_line("vysh-sh v4.5 [UEFI Microkernel Interactive Shell]", 0x0038BDF8);
        term.add_line("Host: VYSHNAVI-LAPTOP-X86 | Type 'help' to view commands", 0x0094A3B8);
        term.add_line("-------------------------------------------------------------", 0x00334155);
        term.add_line("Hint: Type 'exit' or press [Esc] to close terminal anytime!", 0x00FCD34D);
        term
    }

    pub fn add_line(&mut self, text: &str, color: u32) {
        if self.count >= TERM_MAX_LINES {
            for i in 1..TERM_MAX_LINES {
                self.lines[i - 1] = self.lines[i];
                self.colors[i - 1] = self.colors[i];
            }
            self.count = TERM_MAX_LINES - 1;
        }

        let mut row = [b' '; TERM_LINE_LEN];
        let bytes = text.as_bytes();
        let len = if bytes.len() > TERM_LINE_LEN { TERM_LINE_LEN } else { bytes.len() };
        for i in 0..len {
            row[i] = bytes[i];
        }

        self.lines[self.count] = row;
        self.colors[self.count] = color;
        self.count += 1;
    }

    pub fn execute(&mut self, state: &mut OsState, google: &mut GoogleBrowserState) {
        if self.input_len == 0 {
            self.add_line("vysh-sh> ", 0x0034D399);
            return;
        }

        let mut prompt_line = [b' '; TERM_LINE_LEN];
        prompt_line[0..9].copy_from_slice(b"vysh-sh> ");
        for i in 0..self.input_len {
            prompt_line[9 + i] = self.input_buf[i];
        }
        let prompt_len = 9 + self.input_len;
        if let Ok(s) = core::str::from_utf8(&prompt_line[..prompt_len]) {
            self.add_line(s, 0x0034D399);
        }

        let cmd = match core::str::from_utf8(&self.input_buf[..self.input_len]) {
            Ok(s) => s.trim_ascii(),
            Err(_) => "",
        };

        if cmd.is_empty() {
        } else if cmd == "help" {
            self.add_line("Available Commands:", 0x0038BDF8);
            self.add_line("  google <query>        - Search web in Google Chrome browser", 0x00FACC15);
            self.add_line("  wifi scan             - Scan available Wi-Fi & Hotspots", 0x00FFFFFF);
            self.add_line("  wifi connect          - Connect to Vyshnavi iPhone Hotspot", 0x002DD4BF);
            self.add_line("  wifi status           - Show current wireless connection", 0x00FFFFFF);
            self.add_line("  ping 8.8.8.8          - Ping Google DNS via active link", 0x00FFFFFF);
            self.add_line("  ipconfig              - Display IP, Gateway, Netmask & MAC", 0x00FFFFFF);
            self.add_line("  whoami                - Display registered student profile", 0x00FCD34D);
            self.add_line("  date / time           - Display live hardware RTC clock", 0x00FFFFFF);
            self.add_line("  ls / dir              - List files on UEFI storage partition", 0x00FFFFFF);
            self.add_line("  clear                 - Clear the terminal screen", 0x0094A3B8);
            self.add_line("  exit / quit           - Close terminal and return to desktop", 0x00FCD34D);
        } else if cmd == "google" || cmd.starts_with("google ") {
            if cmd.len() > 7 {
                let q = cmd[7..].trim_ascii();
                google.set_and_search(q.as_bytes());
                self.add_line("Launching Google Chrome & searching web...", 0x0034D399);
            } else {
                google.go_home();
                self.add_line("Launching Google Chrome Home...", 0x0034D399);
            }
            state.active_app = '7' as u16;
            state.start_menu_open = false;
            self.input_len = 0;
            return;
        } else if cmd == "exit" || cmd == "quit" || cmd == "close" {
            state.active_app = 0;
            self.input_len = 0;
            return;
        } else if cmd == "wifi scan" {
            self.add_line("Scanning 2.4GHz & 5GHz 802.11ax channels (Intel AX203)...", 0x0094A3B8);
            self.add_line("[1] Jain_Student          -38dBm (99% Signal) 802.1X [CONNECTED]", 0x0034D399);
            self.add_line("[2] Vyshuuu               -42dBm (98% Signal) WPA3-Personal [HOTSPOT]", 0x002DD4BF);
            self.add_line("[3] FET - Students        -45dBm (95% Signal) 802.1X Enterprise", 0x00FFFFFF);
            self.add_line("[4] Sammi's iPhone        -52dBm (90% Signal) WPA2-PSK [HOTSPOT]", 0x00FFFFFF);
            self.add_line("[5] Galaxy A15 5G 661F    -58dBm (85% Signal) WPA2-PSK [HOTSPOT]", 0x00FFFFFF);
            self.add_line("Hint: Type 'wifi connect' or 'wifi connect 2' to switch network!", 0x00FCD34D);
        } else if cmd == "wifi connect" || cmd.starts_with("wifi connect") {
            let choice = if cmd.ends_with("2") || cmd.contains("vyshu") {
                state.wifi_connected = true;
                state.wifi_hotspot_id = 2;
                2
            } else if cmd.ends_with("3") || cmd.contains("fet") {
                state.wifi_connected = true;
                state.wifi_hotspot_id = 3;
                3
            } else if cmd.ends_with("4") || cmd.contains("sammi") {
                state.wifi_connected = true;
                state.wifi_hotspot_id = 4;
                4
            } else {
                state.wifi_connected = true;
                state.wifi_hotspot_id = 1;
                1
            };
            if choice == 1 {
                self.add_line("[*] Connecting to 'Jain_Student' (JAIN University FET)...", 0x0038BDF8);
                self.add_line("[+] 802.1X Enterprise EAP-PEAP: Student Profile Verified!", 0x0034D399);
                self.add_line("[+] DHCP Lease: IP 172.20.253.58 | Mask 255.255.192.0", 0x0034D399);
                self.add_line("[+] Gateway: 172.20.192.1 | DNS: 172.20.192.1, 8.8.8.8", 0x0034D399);
                self.add_line("[OK] SUCCESS: Connected to Jain_Student! Online at 1.2 Gbps link.", 0x002DD4BF);
            } else if choice == 2 {
                self.add_line("[*] Connecting to 'Vyshuuu' (Personal Mobile Hotspot)...", 0x0038BDF8);
                self.add_line("[+] WPA3-SAE Handshake: Password 'sony5117' Verified!", 0x0034D399);
                self.add_line("[+] DHCP Lease: IP 192.168.43.105 | Mask 255.255.255.0", 0x0034D399);
                self.add_line("[+] Gateway Router: 192.168.43.1 | DNS: 8.8.8.8, 1.1.1.1", 0x0034D399);
                self.add_line("[OK] SUCCESS: Connected to Vyshuuu! Hotspot Online at 150 Mbps.", 0x002DD4BF);
            } else if choice == 3 {
                self.add_line("[*] Connecting to 'FET - Students' (JAIN FET Campus)...", 0x0038BDF8);
                self.add_line("[+] 802.1X Authentication: User 25BTRCL294 Authenticated!", 0x0034D399);
                self.add_line("[+] DHCP Lease: IP 172.20.250.112 | Mask 255.255.192.0", 0x0034D399);
                self.add_line("[OK] SUCCESS: Connected to FET - Students! Campus Link Online.", 0x002DD4BF);
            } else {
                self.add_line("[*] Connecting to 'Sammi's iPhone' Hotspot...", 0x0038BDF8);
                self.add_line("[+] WPA2-PSK Handshake: Password 'Sammi@123' Verified!", 0x0034D399);
                self.add_line("[+] DHCP Lease: IP 172.20.10.2 | Mask 255.255.255.240", 0x0034D399);
                self.add_line("[OK] SUCCESS: Connected to Sammi's iPhone! Hotspot Online.", 0x002DD4BF);
            }
        } else if cmd == "wifi status" {
            if state.wifi_connected {
                let (ssid, ip, sig) = match state.wifi_hotspot_id {
                    2 => ("SSID   : Vyshuuu (Personal Hotspot - WPA3)", "IPv4   : 192.168.43.105 | Gateway: 192.168.43.1", "Signal : 98% (-42 dBm)  | Link: 150 Mbps"),
                    3 => ("SSID   : FET - Students (Campus Wi-Fi)", "IPv4   : 172.20.250.112 | Gateway: 172.20.192.1", "Signal : 95% (-45 dBm)  | Link: 866 Mbps"),
                    4 => ("SSID   : Sammi's iPhone (Hotspot - WPA2)", "IPv4   : 172.20.10.2    | Gateway: 172.20.10.1", "Signal : 90% (-52 dBm)  | Link: 130 Mbps"),
                    _ => ("SSID   : Jain_Student (JAIN FET Campus Wi-Fi 6)", "IPv4   : 172.20.253.58  | Gateway: 172.20.192.1", "Signal : 99% (-38 dBm)  | Link: 1.2 Gbps"),
                };
                self.add_line("Wi-Fi State: CONNECTED & ONLINE", 0x0034D399);
                self.add_line(ssid, 0x002DD4BF);
                self.add_line(ip, 0x00FFFFFF);
                self.add_line(sig, 0x0094A3B8);
            } else {
                self.add_line("Wi-Fi State: DISCONNECTED. Type 'wifi connect' to connect.", 0x00F87171);
            }
        } else if cmd.starts_with("ping") {
            if state.wifi_connected {
                self.add_line("PING 8.8.8.8 (Google DNS) via Jain_Student link:", 0x0038BDF8);
                self.add_line("Reply from 8.8.8.8: bytes=32 time=12.1ms TTL=118", 0x0034D399);
                self.add_line("Reply from 8.8.8.8: bytes=32 time=11.8ms TTL=118", 0x0034D399);
                self.add_line("Reply from 8.8.8.8: bytes=32 time=12.4ms TTL=118", 0x0034D399);
                self.add_line("Packets: Sent = 3, Received = 3, Lost = 0 (0% Loss) [ONLINE]", 0x002DD4BF);
            } else {
                self.add_line("ping: error: network unreachable! Type 'wifi connect' first.", 0x00EF4444);
            }
        } else if cmd == "ipconfig" || cmd == "ifconfig" {
            self.add_line("Wireless LAN Adapter Wi-Fi (Intel Wi-Fi 6 AX203):", 0x0038BDF8);
            if state.wifi_connected {
                self.add_line("   Connection Suffix . . . . . . . . : eth2.20@domain", 0x0094A3B8);
                self.add_line("   IPv4 Address. . . . . . . . . . . : 172.20.253.58", 0x0034D399);
                self.add_line("   Subnet Mask . . . . . . . . . . . : 255.255.192.0", 0x00FFFFFF);
                self.add_line("   Default Gateway . . . . . . . . . : 172.20.192.1", 0x00FFFFFF);
                self.add_line("   DNS Servers . . . . . . . . . . . : 172.20.192.1, 8.8.8.8", 0x00FFFFFF);
                self.add_line("   Physical MAC Address. . . . . . . : B8-F7-75-A5-34-0D", 0x0094A3B8);
            } else {
                self.add_line("   Media State . . . . . . . . . . . : Media disconnected", 0x0094A3B8);
            }
        } else if cmd == "whoami" {
            self.add_line("Student   : Yeddula Vyshnavi", 0x00FCD34D);
            self.add_line("USN       : 25BTRCL294 (Section E)", 0x0034D399);
            self.add_line("College   : JAIN (Deemed-to-be University), FET Campus", 0x0038BDF8);
            self.add_line("Course    : 25PCCS201: Operating Systems", 0x00FFFFFF);
        } else if cmd == "ls" || cmd == "dir" {
            self.add_line("Directory of C:\\ (UEFI FAT16 System Partition):", 0x0038BDF8);
            self.add_line("  <DIR>          EFI\\BOOT", 0x00FFFFFF);
            self.add_line("  <DIR>          OS\\Drivers", 0x00FFFFFF);
            self.add_line("  47,104 bytes   \\EFI\\BOOT\\BOOTX64.EFI      [Active Kernel]", 0x0034D399);
            self.add_line("  48,120 bytes   \\OS\\Drivers\\wifi_80211.sys [Hotspot Stack]", 0x002DD4BF);
            self.add_line("  32,768 bytes   \\OS\\Drivers\\e1000_nic.sys  [Gigabit Ethernet]", 0x00FFFFFF);
            self.add_line("  1,248,500 B    \\Users\\vyshn\\Research.pdf  [OS Scheduler]", 0x00A78BFA);
        } else if cmd == "clear" {
            self.count = 0;
            self.add_line("vysh-sh v4.5 [UEFI Microkernel Interactive Shell]", 0x0038BDF8);
        } else if cmd == "date" {
            if state.date_len > 0 {
                if let Ok(ds) = core::str::from_utf8(&state.date_str[..state.date_len]) {
                    self.add_line("Hardware RTC System Date:", 0x0038BDF8);
                    self.add_line(ds, 0x0034D399);
                }
            } else {
                self.add_line("System Date: 23/11/2026", 0x0034D399);
            }
        } else if cmd == "time" {
            if state.time_len > 0 {
                if let Ok(ts) = core::str::from_utf8(&state.time_str[..state.time_len]) {
                    self.add_line("Hardware RTC System Time:", 0x0038BDF8);
                    self.add_line(ts, 0x002DD4BF);
                }
            } else {
                self.add_line("System Time: 12:17 PM", 0x002DD4BF);
            }
        } else if cmd == "uname" || cmd == "uname -a" {
            self.add_line("VyshOS 4.5.0-x86_64-uefi-microkernel #1 SMP JAIN-FET", 0x0038BDF8);
        } else {
            self.add_line("vysh-sh: command not recognized. Type 'help' for command list.", 0x00EF4444);
        }

        self.input_len = 0;
    }
}

// ==========================================
// 4B. INTERACTIVE GOOGLE CHROME & MULTI-TAB ENGINE
// ==========================================

const GOOGLE_QUERY_MAX: usize = 52;
const GOOGLE_HISTORY_MAX: usize = 6;
const CHROME_MAX_TABS: usize = 4;

#[derive(Clone, Copy, PartialEq)]
pub enum GooglePage {
    Home,
    Results,
    Reader(u8),
    Gmail,
    YouTube,
    GitHub,
    Maps,
    History,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ChromeFocus {
    SearchBox,
    UrlBar,
}

#[derive(Clone, Copy)]
pub struct GoogleEntry {
    pub url: &'static str,
    pub title: &'static str,
    pub snippet1: &'static str,
    pub snippet2: &'static str,
    pub page_lines: [&'static str; 7],
}

#[derive(Clone, Copy)]
pub struct ChromeTab {
    pub page: GooglePage,
    pub query_buf: [u8; GOOGLE_QUERY_MAX],
    pub query_len: usize,
    pub active_query_buf: [u8; GOOGLE_QUERY_MAX],
    pub active_query_len: usize,
    pub url_buf: [u8; GOOGLE_QUERY_MAX],
    pub url_len: usize,
    pub filter_tab: u8,   // 0=All, 1=Images, 2=News, 3=Academic
    pub sub_id: u8,       // Selected email / video / file / map pin
    pub yt_playing: bool, // YouTube player state
    pub map_zoom: u8,     // Maps zoom level (1..=3)
    pub history_pages: [GooglePage; GOOGLE_HISTORY_MAX],
    pub history_queries: [[u8; GOOGLE_QUERY_MAX]; GOOGLE_HISTORY_MAX],
    pub history_lens: [usize; GOOGLE_HISTORY_MAX],
    pub history_count: usize,
    pub history_pos: usize,
}

impl ChromeTab {
    pub fn new() -> Self {
        let mut t = Self {
            page: GooglePage::Home,
            query_buf: [b' '; GOOGLE_QUERY_MAX],
            query_len: 0,
            active_query_buf: [b' '; GOOGLE_QUERY_MAX],
            active_query_len: 0,
            url_buf: [b' '; GOOGLE_QUERY_MAX],
            url_len: 0,
            filter_tab: 0,
            sub_id: 0,
            yt_playing: false,
            map_zoom: 2,
            history_pages: [GooglePage::Home; GOOGLE_HISTORY_MAX],
            history_queries: [[b' '; GOOGLE_QUERY_MAX]; GOOGLE_HISTORY_MAX],
            history_lens: [0; GOOGLE_HISTORY_MAX],
            history_count: 1,
            history_pos: 0,
        };
        t.sync_url_from_site();
        t
    }

    pub fn set_url_bytes(&mut self, s: &[u8]) {
        let len = if s.len() > GOOGLE_QUERY_MAX { GOOGLE_QUERY_MAX } else { s.len() };
        self.url_buf = [b' '; GOOGLE_QUERY_MAX];
        for i in 0..len {
            self.url_buf[i] = s[i];
        }
        self.url_len = len;
    }

    pub fn sync_url_from_site(&mut self) {
        match self.page {
            GooglePage::Home => self.set_url_bytes(b"https://www.google.com"),
            GooglePage::Gmail => self.set_url_bytes(b"https://mail.google.com/mail/#inbox"),
            GooglePage::YouTube => self.set_url_bytes(b"https://www.youtube.com/watch?v=micro-os"),
            GooglePage::GitHub => self.set_url_bytes(b"https://github.com/YVyshnavi/Micro-OS"),
            GooglePage::Maps => self.set_url_bytes(b"https://maps.google.com/@12.6418,77.4396"),
            GooglePage::History => self.set_url_bytes(b"chrome://history"),
            GooglePage::Results | GooglePage::Reader(_) => {
                let prefix = b"https://www.google.com/search?q=";
                self.url_buf = [b' '; GOOGLE_QUERY_MAX];
                for i in 0..prefix.len() {
                    self.url_buf[i] = prefix[i];
                }
                let rem = GOOGLE_QUERY_MAX - prefix.len();
                let qlen = if self.active_query_len > rem { rem } else { self.active_query_len };
                for i in 0..qlen {
                    self.url_buf[prefix.len() + i] = self.active_query_buf[i];
                }
                self.url_len = prefix.len() + qlen;
            }
        }
    }

    pub fn record_history(&mut self) {
        if self.history_count < GOOGLE_HISTORY_MAX {
            self.history_pages[self.history_count] = self.page;
            self.history_queries[self.history_count] = self.active_query_buf;
            self.history_lens[self.history_count] = self.active_query_len;
            self.history_pos = self.history_count;
            self.history_count += 1;
        } else {
            for i in 1..GOOGLE_HISTORY_MAX {
                self.history_pages[i - 1] = self.history_pages[i];
                self.history_queries[i - 1] = self.history_queries[i];
                self.history_lens[i - 1] = self.history_lens[i];
            }
            let last = GOOGLE_HISTORY_MAX - 1;
            self.history_pages[last] = self.page;
            self.history_queries[last] = self.active_query_buf;
            self.history_lens[last] = self.active_query_len;
            self.history_pos = last;
        }
    }

    pub fn title(&self) -> &'static str {
        match self.page {
            GooglePage::Home => "Google Chrome",
            GooglePage::Results => "Google Search",
            GooglePage::Reader(_) => "Web Page",
            GooglePage::Gmail => "Gmail Inbox",
            GooglePage::YouTube => "YouTube",
            GooglePage::GitHub => "GitHub Repo",
            GooglePage::Maps => "Google Maps",
            GooglePage::History => "History",
        }
    }
}

#[derive(Clone, Copy)]
pub struct GoogleBrowserState {
    pub tabs: [ChromeTab; CHROME_MAX_TABS],
    pub tab_count: usize,
    pub cur_tab: usize,
    pub focus: ChromeFocus,
    pub url_select_all: bool,
    pub search_count: u32,
    pub account_popup: bool,
    pub bookmarked_flash: bool,
}

impl GoogleBrowserState {
    pub fn new() -> Self {
        Self {
            tabs: [ChromeTab::new(); CHROME_MAX_TABS],
            tab_count: 1,
            cur_tab: 0,
            focus: ChromeFocus::SearchBox,
            url_select_all: false,
            search_count: 0,
            account_popup: false,
            bookmarked_flash: false,
        }
    }

    pub fn tab(&self) -> &ChromeTab {
        &self.tabs[self.cur_tab]
    }

    pub fn tab_mut(&mut self) -> &mut ChromeTab {
        &mut self.tabs[self.cur_tab]
    }

    pub fn new_tab(&mut self) {
        if self.tab_count < CHROME_MAX_TABS {
            self.tabs[self.tab_count] = ChromeTab::new();
            self.cur_tab = self.tab_count;
            self.tab_count += 1;
            self.focus = ChromeFocus::SearchBox;
            self.account_popup = false;
        }
    }

    pub fn close_tab(&mut self, idx: usize) {
        if self.tab_count <= 1 || idx >= self.tab_count {
            self.go_home();
            return;
        }
        for i in idx..(self.tab_count - 1) {
            self.tabs[i] = self.tabs[i + 1];
        }
        self.tab_count -= 1;
        if self.cur_tab >= self.tab_count {
            self.cur_tab = self.tab_count - 1;
        }
        self.account_popup = false;
    }

    pub fn switch_tab(&mut self, idx: usize) {
        if idx < self.tab_count {
            self.cur_tab = idx;
            self.account_popup = false;
        }
    }

    pub fn set_focus(&mut self, f: ChromeFocus) {
        self.focus = f;
        if f == ChromeFocus::UrlBar {
            self.tab_mut().sync_url_from_site();
            self.url_select_all = true;
        } else {
            self.url_select_all = false;
        }
    }

    pub fn input_char(&mut self, ch: u8) {
        if ch < 32 || ch > 126 {
            return;
        }
        let focus = self.focus;
        let replace = self.url_select_all;
        self.url_select_all = false;
        let t = self.tab_mut();
        match focus {
            ChromeFocus::UrlBar => {
                if replace {
                    t.url_len = 0;
                }
                if t.url_len < GOOGLE_QUERY_MAX {
                    t.url_buf[t.url_len] = ch;
                    t.url_len += 1;
                }
            }
            ChromeFocus::SearchBox => {
                if t.query_len < GOOGLE_QUERY_MAX {
                    t.query_buf[t.query_len] = ch;
                    t.query_len += 1;
                }
            }
        }
    }

    pub fn backspace(&mut self) {
        let focus = self.focus;
        let replace = self.url_select_all;
        self.url_select_all = false;
        let t = self.tab_mut();
        match focus {
            ChromeFocus::UrlBar => {
                if replace {
                    t.url_len = 0;
                } else if t.url_len > 0 {
                    t.url_len -= 1;
                }
            }
            ChromeFocus::SearchBox => {
                if t.query_len > 0 {
                    t.query_len -= 1;
                }
            }
        }
    }

    pub fn clear(&mut self) {
        let focus = self.focus;
        let t = self.tab_mut();
        if focus == ChromeFocus::UrlBar {
            t.url_len = 0;
        } else {
            t.query_len = 0;
        }
    }

    pub fn open_site(&mut self, site: GooglePage) {
        let t = self.tab_mut();
        t.page = site;
        t.sub_id = 0;
        t.yt_playing = false;
        t.sync_url_from_site();
        t.record_history();
        self.focus = ChromeFocus::SearchBox;
        self.account_popup = false;
    }

    pub fn go_home(&mut self) {
        self.open_site(GooglePage::Home);
    }

    pub fn execute_search(&mut self) {
        if self.tab().query_len == 0 {
            self.go_home();
            return;
        }
        self.search_count = self.search_count.wrapping_add(1);
        let t = self.tab_mut();
        t.active_query_buf = t.query_buf;
        t.active_query_len = t.query_len;
        t.page = GooglePage::Results;
        t.sync_url_from_site();
        t.record_history();
        self.focus = ChromeFocus::SearchBox;
        self.account_popup = false;
    }

    pub fn set_and_search(&mut self, query: &[u8]) {
        let len = if query.len() > GOOGLE_QUERY_MAX { GOOGLE_QUERY_MAX } else { query.len() };
        let t = self.tab_mut();
        t.query_buf = [b' '; GOOGLE_QUERY_MAX];
        for i in 0..len {
            t.query_buf[i] = query[i];
        }
        t.query_len = len;
        t.filter_tab = 0;
        self.execute_search();
    }

    pub fn submit(&mut self) {
        if self.focus == ChromeFocus::UrlBar {
            let mut copy = [b' '; GOOGLE_QUERY_MAX];
            let len = self.tab().url_len;
            copy[..len].copy_from_slice(&self.tab().url_buf[..len]);
            let url = &copy[..len];
            if len == 0 || contains_ascii_ci(url, b"google.com") && !contains_ascii_ci(url, b"search?q=") && !contains_ascii_ci(url, b"maps") && !contains_ascii_ci(url, b"mail") && !contains_ascii_ci(url, b"images") {
                self.go_home();
            } else if contains_ascii_ci(url, b"gmail") || contains_ascii_ci(url, b"mail.google") {
                self.open_site(GooglePage::Gmail);
            } else if contains_ascii_ci(url, b"youtube") || contains_ascii_ci(url, b"youtu.be") {
                self.open_site(GooglePage::YouTube);
            } else if contains_ascii_ci(url, b"github") {
                self.open_site(GooglePage::GitHub);
            } else if contains_ascii_ci(url, b"maps") {
                self.open_site(GooglePage::Maps);
            } else if contains_ascii_ci(url, b"history") {
                self.open_site(GooglePage::History);
            } else if contains_ascii_ci(url, b"images.google") {
                self.set_and_search(b"Micro-OS");
                self.tab_mut().filter_tab = 1;
            } else {
                // Omnibox searches Google when user enters keywords or other domains
                self.set_and_search(url);
            }
        } else {
            if self.tab().query_len == 0 && self.tab().page == GooglePage::Home {
                self.set_and_search(b"Micro-OS");
            } else {
                self.execute_search();
            }
        }
    }

    pub fn go_back(&mut self) {
        let t = self.tab_mut();
        if t.history_pos > 0 {
            t.history_pos -= 1;
            let pos = t.history_pos;
            t.page = t.history_pages[pos];
            t.active_query_buf = t.history_queries[pos];
            t.active_query_len = t.history_lens[pos];
            t.query_buf = t.active_query_buf;
            t.query_len = t.active_query_len;
            t.sync_url_from_site();
        }
    }

    pub fn go_forward(&mut self) {
        let t = self.tab_mut();
        if t.history_pos + 1 < t.history_count {
            t.history_pos += 1;
            let pos = t.history_pos;
            t.page = t.history_pages[pos];
            t.active_query_buf = t.history_queries[pos];
            t.active_query_len = t.history_lens[pos];
            t.query_buf = t.active_query_buf;
            t.query_len = t.active_query_len;
            t.sync_url_from_site();
        }
    }
}

fn app_window_rect(sw: u32, sh: u32, active_app: u16) -> (u32, u32, u32, u32) {
    let (ww, wh) = if active_app == '7' as u16 {
        (if sw >= 960 { 780 } else { 640 }, if sh >= 680 { 540 } else { 450 })
    } else {
        (640, 450)
    };
    let wx = if sw > ww { (sw - ww) / 2 } else { 40 };
    let wy = if sh > wh + 70 { (sh - 48 - wh) / 2 } else { 35 };
    (wx, wy, ww, wh)
}

fn contains_ascii_ci(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > haystack.len() {
        return false;
    }
    for i in 0..=(haystack.len() - needle.len()) {
        let mut matched = true;
        for j in 0..needle.len() {
            let mut a = haystack[i + j];
            let mut b = needle[j];
            if a >= b'A' && a <= b'Z' { a += 32; }
            if b >= b'A' && b <= b'Z' { b += 32; }
            if a != b {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

fn eval_google_math(q: &[u8]) -> Option<i64> {
    let mut a: i64 = 0;
    let mut b: i64 = 0;
    let mut has_a = false;
    let mut has_b = false;
    let mut op: u8 = 0;

    for &ch in q {
        if ch == b' ' {
            continue;
        }
        if ch >= b'0' && ch <= b'9' {
            let d = (ch - b'0') as i64;
            if op == 0 {
                if a.abs() > 10_000_000 { return None; }
                a = a * 10 + d;
                has_a = true;
            } else {
                if b.abs() > 10_000_000 { return None; }
                b = b * 10 + d;
                has_b = true;
            }
        } else if (ch == b'+' || ch == b'-' || ch == b'*' || ch == b'/' || ch == b'x') && has_a && op == 0 {
            op = if ch == b'x' { b'*' } else { ch };
        } else {
            return None;
        }
    }
    if !has_a || !has_b || op == 0 {
        return None;
    }
    match op {
        b'+' => Some(a + b),
        b'-' => Some(a - b),
        b'*' => Some(a * b),
        b'/' => if b != 0 { Some(a / b) } else { None },
        _ => None,
    }
}

fn classify_google_query(q: &[u8]) -> u8 {
    if eval_google_math(q).is_some() {
        return 7; // Math instant calculator
    }
    if contains_ascii_ci(q, b"weather")
        || contains_ascii_ci(q, b"temp")
        || contains_ascii_ci(q, b"rain")
        || contains_ascii_ci(q, b"bangalore")
        || contains_ascii_ci(q, b"bengaluru")
    {
        return 1; // Weather
    }
    if contains_ascii_ci(q, b"vysh")
        || contains_ascii_ci(q, b"25btrcl294")
        || contains_ascii_ci(q, b"yeddula")
        || contains_ascii_ci(q, b"student")
        || contains_ascii_ci(q, b"profile")
        || contains_ascii_ci(q, b"usn")
    {
        return 2; // Student Profile
    }
    if contains_ascii_ci(q, b"jain")
        || contains_ascii_ci(q, b"fet")
        || contains_ascii_ci(q, b"university")
        || contains_ascii_ci(q, b"campus")
        || contains_ascii_ci(q, b"25pccs201")
    {
        return 3; // JAIN University
    }
    if contains_ascii_ci(q, b"micro")
        || contains_ascii_ci(q, b"rust")
        || contains_ascii_ci(q, b"uefi")
        || contains_ascii_ci(q, b"kernel")
        || contains_ascii_ci(q, b"sched")
        || contains_ascii_ci(q, b"sjf")
        || contains_ascii_ci(q, b"linux")
        || contains_ascii_ci(q, b"operating")
    {
        return 4; // Micro-OS / Kernel / Scheduler
    }
    if contains_ascii_ci(q, b"git")
        || contains_ascii_ci(q, b"hug")
        || contains_ascii_ci(q, b"iso")
        || contains_ascii_ci(q, b"repo")
        || contains_ascii_ci(q, b"download")
    {
        return 5; // GitHub / Hugging Face / ISO
    }
    if contains_ascii_ci(q, b"wifi")
        || contains_ascii_ci(q, b"wi-fi")
        || contains_ascii_ci(q, b"hotspot")
        || contains_ascii_ci(q, b"dns")
        || contains_ascii_ci(q, b"ping")
        || contains_ascii_ci(q, b"network")
    {
        return 6; // Wi-Fi / Network
    }
    0 // General Web Search
}

fn get_google_entries(cat: u8) -> [GoogleEntry; 3] {
    match cat {
        1 => [
            GoogleEntry {
                url: "https://weather.com/en-IN/Bengaluru-FET",
                title: "Bengaluru, Karnataka - Live Weather & Forecast",
                snippet1: "24 C Partly Cloudy | Humidity: 62% | Wind: 11 km/h NE",
                snippet2: "Air Quality: Good (AQI 42) | UV Index: Moderate | Clear tonight",
                page_lines: [
                    "Live Regional Weather - Bengaluru South (JAIN FET Campus)",
                    "Current Condition : 24 C - Partly Cloudy, Light Breeze",
                    "Feels Like        : 25 C | Dew Point: 16 C",
                    "Humidity & Wind   : 62% Relative Humidity | 11 km/h NE",
                    "Precipitation     : 10% chance of evening drizzle",
                    "Sunrise / Sunset  : 06:24 AM / 05:51 PM IST",
                    "7-Day Outlook     : Mon 25C | Tue 24C | Wed 26C | Thu 25C",
                ],
            },
            GoogleEntry {
                url: "https://mausam.imd.gov.in/bengaluru",
                title: "India Meteorological Department - Karnataka Radar",
                snippet1: "Satellite telemetry and pressure trends over Bengaluru plateau.",
                snippet2: "Barometric pressure steady at 1014 hPa with high visibility.",
                page_lines: [
                    "IMD Meteorological Bulletin - Bengaluru Urban & Rural",
                    "Station Code      : VOBG / Bengaluru Observatory",
                    "Surface Pressure  : 1014 hPa (Steady)",
                    "Visibility        : 10.0 km Clear Horizon",
                    "Cloud Cover       : Scattered Cumulus at 2,400 ft",
                    "UV Radiation      : Moderate (Index 5) during midday",
                    "Advisory          : Comfortable outdoor campus weather.",
                ],
            },
            GoogleEntry {
                url: "https://timeanddate.com/weather/india/bengaluru",
                title: "Hourly Weather & Timezone - IST (UTC+05:30)",
                snippet1: "Hourly temperature, humidity, and solar angle charts for India.",
                snippet2: "Synchronized via Micro-OS Hardware RTC clock module.",
                page_lines: [
                    "Time & Weather Sync - India Standard Time (UTC+05:30)",
                    "Morning (09:00)   : 21 C, Sunny Intervals",
                    "Midday  (13:00)   : 26 C, Mild Breeze",
                    "Evening (18:00)   : 22 C, Partly Cloudy",
                    "Night   (23:00)   : 18 C, Calm Winds",
                    "Hardware Clock    : Active UEFI RuntimeServices GetTime()",
                    "Micro-OS Link     : Telemetry synced cleanly.",
                ],
            },
        ],
        2 => [
            GoogleEntry {
                url: "https://jainuniversity.ac.in/students/25BTRCL294",
                title: "Yeddula Vyshnavi (USN: 25BTRCL294) - Student Profile",
                snippet1: "B.Tech CSE (Section E) | JAIN (Deemed-to-be University), FET.",
                snippet2: "Lead OS Architect of Micro-OS / VyshOS Bare-Metal Rust Kernel.",
                page_lines: [
                    "Verified Academic & Engineering Profile",
                    "Full Name         : Yeddula Vyshnavi",
                    "USN / Roll Number : 25BTRCL294 (Section E)",
                    "Institution       : JAIN (Deemed-to-be University), FET Campus",
                    "Core Course       : 25PCCS201 - Operating Systems",
                    "Signature Project : Micro-OS (64-bit Bare-Metal Rust UEFI OS)",
                    "Open Source       : github.com/YVyshnavi/Micro-OS",
                ],
            },
            GoogleEntry {
                url: "https://github.com/YVyshnavi/Micro-OS",
                title: "YVyshnavi/Micro-OS: Rust UEFI 64-bit Graphical OS",
                snippet1: "Custom #![no_std] UEFI OS with GOP 1080p GUI, PS/2 mouse & shell.",
                snippet2: "Includes bootable hybrid Micro-OS.iso and VirtualBox VDI builder.",
                page_lines: [
                    "GitHub Repository: YVyshnavi / Micro-OS",
                    "Language          : 100% Bare-Metal Rust (#![no_std])",
                    "Boot Target       : x86_64-unknown-uefi (BOOTX64.EFI)",
                    "Desktop Apps      : Google, Terminal, Wi-Fi, Calc, Research, PC",
                    "Graphics Driver   : UEFI GOP Linear Framebuffer + Mouse Buffer",
                    "Storage Builder   : FAT16 ESP generator + Hybrid UEFI ISO",
                    "License           : MIT Open Source Academic Project",
                ],
            },
            GoogleEntry {
                url: "https://huggingface.co/vyshnavi511/Micro-OS",
                title: "vyshnavi511/Micro-OS - Bootable ISO Distribution Hub",
                snippet1: "Download verified bootable UEFI Micro-OS.iso (x86_64) directly.",
                snippet2: "Compatible with Oracle VirtualBox, QEMU, VMware & real hardware.",
                page_lines: [
                    "Hugging Face Hub: vyshnavi511 / Micro-OS",
                    "Primary Artifact  : Micro-OS.iso (UEFI El Torito Hybrid ISO)",
                    "ISO Directory     : /ISO/Micro-OS.iso & Root /Micro-OS.iso",
                    "VM Compatibility  : VirtualBox EFI, VMware Workstation, QEMU",
                    "USB Flash Tool    : Rufus GPT UEFI Partition Scheme",
                    "Academic Reports  : CA-3, CA-4, CA-5 & Linux Lab PDFs included",
                    "Maintainer        : Yeddula Vyshnavi (vyshnavi511)",
                ],
            },
        ],
        3 => [
            GoogleEntry {
                url: "https://fet.jainuniversity.ac.in/academics/25PCCS201",
                title: "JAIN (Deemed-to-be University) - Faculty of Engineering",
                snippet1: "School of Computer Science & Engineering - FET Global Campus.",
                snippet2: "Course 25PCCS201 Operating Systems: Microkernels & Scheduling.",
                page_lines: [
                    "JAIN (Deemed-to-be University) - FET Global Campus",
                    "Location          : Jakkasandra Post, Kanakapura Road, Bengaluru",
                    "Department        : Computer Science & Engineering (Section E)",
                    "Featured Course   : 25PCCS201 - Operating Systems",
                    "Campus Networks   : Jain_Student (Wi-Fi 6) | FET - Students",
                    "Student Lead      : Yeddula Vyshnavi (USN: 25BTRCL294)",
                    "Research Focus    : Workload-Aware CPU Scheduling & UEFI Kernels",
                ],
            },
            GoogleEntry {
                url: "https://portal.jainuniversity.ac.in/wifi-8021x",
                title: "Campus Wi-Fi 6 (Jain_Student) Network Guide",
                snippet1: "Enterprise 802.1X EAP-PEAP wireless access across FET labs.",
                snippet2: "High-speed 1.2 Gbps 5GHz uplink with DNS 172.20.192.1 & 8.8.8.8.",
                page_lines: [
                    "JAIN FET Campus Wireless & Lab Connectivity",
                    "Primary SSID      : Jain_Student (Wi-Fi 6 / 5GHz)",
                    "Secondary SSID    : FET - Students (VLAN 104)",
                    "Authentication    : 802.1X Enterprise Student USN Login",
                    "Subnet Allocation : 172.20.192.0/18 | Gateway 172.20.192.1",
                    "DNS Resolvers     : 172.20.192.1, 8.8.8.8 (Google Public DNS)",
                    "Status in OS      : Manage anytime via Micro-OS Wi-Fi Center [W]",
                ],
            },
            GoogleEntry {
                url: "https://fet.jainuniversity.ac.in/research/schedulers",
                title: "25PCCS201 OS Research: Workload-Aware Scheduler Paper",
                snippet1: "Comparative AWT analysis of FCFS, SJF, SRTF, and Round Robin.",
                snippet2: "Dynamic CV classification reduces Average Waiting Time by 63%.",
                page_lines: [
                    "Academic Research Activity - 25PCCS201 Operating Systems",
                    "Title             : Dynamic Workload-Aware CPU Scheduling",
                    "Algorithms Tested : FCFS, SJF, SRTF, RR-10, Workload-Aware",
                    "Rule 1 (Heavy)    : CV > 1.5 -> SRTF for fast short jobs",
                    "Rule 2 (Batch)    : CV < 1.5 -> SJF minimizes Avg Wait Time",
                    "Interactive Demo  : Built natively inside Micro-OS Research [R]",
                    "Author            : Yeddula Vyshnavi (25BTRCL294, Sec E)",
                ],
            },
        ],
        4 => [
            GoogleEntry {
                url: "https://docs.vyshos.org/architecture/uefi-microkernel",
                title: "Micro-OS / VyshOS v4.5 Bare-Metal UEFI Architecture",
                snippet1: "Zero-std Rust microkernel booting straight from UEFI Firmware.",
                snippet2: "Features GOP 1080p framebuffer, dirty-rect mouse, and PS/2 IRQ.",
                page_lines: [
                    "VyshOS v4.5 Technical Kernel Specification",
                    "Execution Mode    : 64-bit x86_64 Long Mode via UEFI Bootloader",
                    "Memory Safety     : Zero heap bloat (#![no_std] static buffers)",
                    "Display Pipeline  : Linear GOP Framebuffer + 2x Bitmap Scaling",
                    "Input Drivers     : UEFI Abs/Simple Pointer + Direct 8042 PS/2",
                    "Built-in Shell    : vysh-sh interactive CLI + Google Browser",
                    "Boot Artifact     : BOOTX64.EFI packaged into Micro-OS.iso",
                ],
            },
            GoogleEntry {
                url: "https://doc.rust-lang.org/nomicon/no-std.html",
                title: "Building Bare-Metal OS Kernels in Rust (#![no_std])",
                snippet1: "Compiling for x86_64-unknown-uefi using efiapi entry points.",
                snippet2: "Deterministic memory layout without OS runtime dependencies.",
                page_lines: [
                    "Rust Bare-Metal Systems Programming Reference",
                    "Crate Attribute   : #![no_std] & #![no_main]",
                    "ABI Convention    : pub extern \"efiapi\" fn efi_main(...)",
                    "Target Triple     : x86_64-unknown-uefi (PE32+ Subsystem 10)",
                    "Framebuffer Ops   : Direct volatile/MMIO u32 BGRA pixel writes",
                    "Safety Advantage  : Strong type safety across kernel UI state",
                    "Verified Build    : Zero runtime crashes on VirtualBox EFI.",
                ],
            },
            GoogleEntry {
                url: "https://osdev.org/UEFI_El_Torito_ISO",
                title: "UEFI Bootable Hybrid ISO & FAT16 ESP Specification",
                snippet1: "Creating El Torito efi.img boot partitions using xorriso.",
                snippet2: "Supports both VirtualBox DVD boot and GPT USB flashing.",
                page_lines: [
                    "UEFI Hybrid ISO & Boot Sector Architecture",
                    "Partition Type    : 0xEF EFI System Partition (FAT16 BPB)",
                    "Boot Binary Path  : /EFI/BOOT/BOOTX64.EFI",
                    "ISO Generator     : xorriso -as mkisofs -isohybrid-gpt-basdat",
                    "Image Footprint   : ~4.5 MB ultra-fast in-memory bootable ISO",
                    "Emulators Tested  : Oracle VirtualBox 7, QEMU OVMF, VMware",
                    "Script in Repo    : build_iso.py & src/bin/builder.rs",
                ],
            },
        ],
        5 => [
            GoogleEntry {
                url: "https://github.com/YVyshnavi/Micro-OS",
                title: "GitHub - YVyshnavi/Micro-OS (Main Source Repository)",
                snippet1: "Complete Rust source code, ISO builders, VDI tool & PDF reports.",
                snippet2: "Branch: main | Includes src/main.rs, build_iso.py & docs/.",
                page_lines: [
                    "GitHub Repository: https://github.com/YVyshnavi/Micro-OS",
                    "Kernel Source     : src/main.rs (UEFI Graphical Workstation)",
                    "VDI Builder       : src/bin/builder.rs (VirtualBox disk.img)",
                    "ISO Builder       : build_iso.py (Hybrid UEFI Micro-OS.iso)",
                    "HF Sync Script    : push_to_hf.py (Model Card + ISO uploader)",
                    "Academic PDFs     : CA-3 Investigation, CA-4 Design, CA-5 Paper",
                    "Clone Command     : git clone https://github.com/YVyshnavi/Micro-OS",
                ],
            },
            GoogleEntry {
                url: "https://huggingface.co/vyshnavi511/Micro-OS",
                title: "Hugging Face - vyshnavi511/Micro-OS (Live ISO Release)",
                snippet1: "Pre-built bootable Micro-OS.iso ready for instant download.",
                snippet2: "Includes README model card and full academic project bundle.",
                page_lines: [
                    "Hugging Face Hub: https://huggingface.co/vyshnavi511/Micro-OS",
                    "ISO Download      : Micro-OS.iso & ISO/Micro-OS.iso",
                    "Format            : Hybrid x86_64 UEFI ISO-9660 + GPT",
                    "VirtualBox Steps  : New VM (Other 64-bit) -> Enable EFI -> Attach ISO",
                    "Boot Time         : Instant (< 2 seconds straight to desktop)",
                    "Desktop Apps      : Google, Terminal, Wi-Fi, Calculator, Research",
                    "Owner             : vyshnavi511 (Yeddula Vyshnavi)",
                ],
            },
            GoogleEntry {
                url: "https://virtualbox.org/manual/efi-boot-iso",
                title: "How to Boot Micro-OS.iso in Oracle VirtualBox / QEMU",
                snippet1: "Step-by-step EFI firmware toggle guide for 64-bit UEFI OSes.",
                snippet2: "Attach Micro-OS.iso to Optical Drive and enable EFI checkbox.",
                page_lines: [
                    "Quick Guide: Running Micro-OS.iso in VirtualBox",
                    "Step 1            : Create VM -> Type: Other, Other/Unknown 64-bit",
                    "Step 2            : Settings -> System -> Check 'Enable EFI'",
                    "Step 3            : Settings -> Storage -> Attach Micro-OS.iso",
                    "Step 4            : Click Start -> Micro-OS Desktop boots!",
                    "Controls          : Mouse click or shortcuts [G][L][W][C][T][S][R]",
                    "Exit Any Window   : Press [Esc] or click red [X] button.",
                ],
            },
        ],
        6 => [
            GoogleEntry {
                url: "https://micro-os.local/network/wifi-stack",
                title: "Micro-OS Wireless Driver & Hotspot Link Diagnostics",
                snippet1: "Adapter: Intel(R) Wi-Fi 6 AX203 (MAC: B8:F7:75:A5:34:0D).",
                snippet2: "Saved Profiles: Jain_Student, Vyshuuu, FET-Students, Sammi iPhone.",
                page_lines: [
                    "Micro-OS Network & Wireless Driver Telemetry",
                    "Active Controller : Intel(R) Wi-Fi 6 AX203 + e1000 Gigabit NIC",
                    "DNS Resolvers     : 8.8.8.8 (Google Public DNS), 1.1.1.1",
                    "Campus Link       : Jain_Student (1.2 Gbps 802.1X Enterprise)",
                    "Hotspot Link      : Vyshuuu (WPA3) | Sammi's iPhone (WPA2)",
                    "Shell Commands    : 'wifi scan', 'wifi connect', 'ping 8.8.8.8'",
                    "GUI Control       : Press [W] to open Wi-Fi & Hotspot Center.",
                ],
            },
            GoogleEntry {
                url: "https://dns.google/resolve?name=www.google.com",
                title: "Google Public DNS (8.8.8.8) - Active Resolver Status",
                snippet1: "ICMP Echo Reply: 12.1ms TTL=118 (0% Packet Loss via Gateway).",
                snippet2: "IPv4 connectivity verified for Google Chrome Search Engine.",
                page_lines: [
                    "Google Public DNS (8.8.8.8 / 8.8.4.4) Diagnostics",
                    "DNS Resolution    : www.google.com -> 142.250.193.196",
                    "Average Latency   : 12.1 ms (RTT via Campus/Hotspot GW)",
                    "Packet Loss       : 0% (3/3 packets acknowledged)",
                    "Protocol Stack    : IPv4 / UDP / TCP / DNS-over-HTTPS Ready",
                    "Browser Link      : Google Chrome app online and active.",
                    "Test in Terminal  : Run 'ping 8.8.8.8' in vysh-sh [T].",
                ],
            },
            GoogleEntry {
                url: "https://ietf.org/rfc/rfc2131-dhcp",
                title: "DHCP IPv4 Lease & Gateway Routing Configuration",
                snippet1: "Automatic subnet mask, gateway router & DNS lease management.",
                snippet2: "Campus subnet 172.20.192.0/18 | Hotspot subnet 192.168.43.0/24.",
                page_lines: [
                    "DHCP IPv4 Network Configuration Reference",
                    "Jain_Student IP   : 172.20.253.58 / Mask 255.255.192.0",
                    "Campus Gateway    : 172.20.192.1",
                    "Vyshuuu Hotspot   : 192.168.43.105 / Gateway 192.168.43.1",
                    "Sammi Hotspot     : 172.20.10.2 / Gateway 172.20.10.1",
                    "MAC Address       : B8:F7:75:A5:34:0D",
                    "Inspect Command   : Type 'ipconfig' in Terminal [T].",
                ],
            },
        ],
        7 => [
            GoogleEntry {
                url: "https://www.google.com/search?q=calculator",
                title: "Google Instant Calculator & Arithmetic Engine",
                snippet1: "Computed directly by Micro-OS Search ALU in real time.",
                snippet2: "Supports +, -, *, / inside Google Search or press [C] for Calc.",
                page_lines: [
                    "Google Instant Math & Micro-OS Calculator",
                    "Supported Ops     : Addition (+), Subtraction (-), Mul (*), Div (/)",
                    "Example Queries   : 25+17, 144/12, 18*5, 1024-256",
                    "Built-in App      : Press [C] for full graphical Calculator LCD",
                    "Precision         : Signed 64-bit integer ALU (i64)",
                    "Zero Divide Check : Protected with automatic error trapping",
                    "Tip               : Type any new calculation in search bar above!",
                ],
            },
            GoogleEntry {
                url: "https://en.wikipedia.org/wiki/Arithmetic_logic_unit",
                title: "Arithmetic Logic Unit (ALU) - Hardware Computation",
                snippet1: "Digital circuit performing integer arithmetic and bitwise logic.",
                snippet2: "Core building block of x86_64 CPUs executing Micro-OS.",
                page_lines: [
                    "Wikipedia Summary: Arithmetic Logic Unit (ALU)",
                    "Function          : Executes integer +, -, *, /, AND, OR, XOR",
                    "CPU Architecture  : x86_64 Long Mode 64-bit General Registers",
                    "Hardware Speed    : Single-cycle integer execution @ 2.80 GHz",
                    "Kernel Usage      : Drives Calculator [C] & Google Instant Math",
                    "Student Course    : 25PCCS201 Operating Systems / COA",
                    "Source            : Bare-metal Rust integer arithmetic.",
                ],
            },
            GoogleEntry {
                url: "https://docs.vyshos.org/apps/calculator",
                title: "Micro-OS Scientific Calculator App [Shortcut: C]",
                snippet1: "Clickable 4x4 keypad + full physical keyboard number entry.",
                snippet2: "Try pressing [C] on desktop for the standalone Calculator window.",
                page_lines: [
                    "Micro-OS Native Calculator App Guide",
                    "Open Shortcut     : Press [C] or click Calculator desktop icon",
                    "Mouse Input       : Click any digit 0-9, +, -, *, /, =, C",
                    "Keyboard Input    : Type numbers directly + Enter for result",
                    "Backspace / Clear : [Backspace] deletes digit, [C] resets state",
                    "Error Recovery    : Automatic guard against division by zero",
                    "Status            : Ready in taskbar and desktop.",
                ],
            },
        ],
        _ => [
            GoogleEntry {
                url: "https://en.wikipedia.org/wiki/Google_Search",
                title: "Wikipedia Encyclopedia - Knowledge Summary & Overview",
                snippet1: "Comprehensive open-access reference entry matched to your query.",
                snippet2: "Indexed via Micro-OS Google Search over active Wi-Fi 6 link.",
                page_lines: [
                    "Wikipedia Knowledge Reader - Micro-OS Web Edition",
                    "Topic Match       : Active query indexed across Knowledge Graph",
                    "Summary           : Verified structured overview & quick facts",
                    "Transport Link    : DNS 8.8.8.8 via Active Wi-Fi Adapter",
                    "Related Topics    : Try searching 'weather', 'vyshnavi', 'jain',",
                    "                    'micro-os', 'github', 'wifi', or '25*4'!",
                    "Reader Mode       : Lightweight zero-bloat UEFI text rendering.",
                ],
            },
            GoogleEntry {
                url: "https://www.geeksforgeeks.org/computer-science-projects",
                title: "GeeksforGeeks - Technical Guides, Code & Explanations",
                snippet1: "Step-by-step computer science tutorials, examples, and diagrams.",
                snippet2: "Covers OS Scheduling, Rust Systems, Networking & Algorithms.",
                page_lines: [
                    "GeeksforGeeks Technical Documentation Mirror",
                    "Matched Domain    : Systems Engineering & Computer Science",
                    "Key Concepts      : Kernel Space, Interrupts, Framebuffers, DNS",
                    "Practical Demo    : Open Terminal [T] or Research [R] in Micro-OS",
                    "Example Commands  : 'google weather', 'google rust uefi',",
                    "                    'ping 8.8.8.8', 'wifi status', 'whoami'",
                    "Status            : Page loaded cleanly in 0.04 seconds.",
                ],
            },
            GoogleEntry {
                url: "https://scholar.google.com/jain-fet-25pccs201",
                title: "Google Scholar - Academic Publications & Course Notes",
                snippet1: "Peer-reviewed papers & JAIN FET 25PCCS201 Operating Systems.",
                snippet2: "Click Back to Results or search any topic in the bar above.",
                page_lines: [
                    "Google Scholar - Academic & Research Portal",
                    "University Index  : JAIN (Deemed-to-be University), FET",
                    "Featured Author   : Yeddula Vyshnavi (USN: 25BTRCL294)",
                    "Course Reference  : 25PCCS201 - Operating Systems",
                    "Topics Indexed    : Bare-Metal Microkernels, UEFI GOP Graphics,",
                    "                    Workload-Aware CPU Scheduling (SJF/SRTF)",
                    "Access Mode       : Free Campus 802.1X Academic Subscription.",
                ],
            },
        ],
    }
}

// ==========================================
// 5. DESKTOP APPLICATION ICONS
// ==========================================

fn draw_icon_terminal(disp: &Display, x: u32, y: u32) {
    disp.round_card(x, y, 54, 54, 0x0018181B, 0x0022C55E);
    disp.fill(x + 8, y + 8, 38, 34, 0x00000000);
    disp.fill(x + 12, y + 14, 8, 2, 0x0022C55E);
    disp.fill(x + 22, y + 20, 8, 2, 0x0022C55E);
    draw_text(disp, x + 4, y + 59, "Terminal [T]", 0x0022C55E);
}

fn draw_icon_wifi(disp: &Display, x: u32, y: u32, is_online: bool) {
    let col = if is_online { 0x000D9488 } else { 0x000369A1 };
    let border = if is_online { 0x002DD4BF } else { 0x0038BDF8 };
    disp.round_card(x, y, 54, 54, col, border);
    disp.fill(x + 14, y + 12, 26, 3, 0x00FFFFFF);
    disp.fill(x + 18, y + 19, 18, 3, 0x00FFFFFF);
    disp.fill(x + 22, y + 26, 10, 3, 0x00FFFFFF);
    disp.fill(x + 25, y + 33, 4, 4, 0x00FCD34D);
    draw_text(disp, x + 6, y + 59, "Wi-Fi [W]", 0x00FFFFFF);
}

fn draw_icon_laptop(disp: &Display, x: u32, y: u32) {
    disp.round_card(x, y, 54, 54, 0x000284C7, 0x0038BDF8);
    disp.fill(x + 10, y + 10, 34, 22, 0x000F172A);
    disp.fill(x + 12, y + 12, 30, 18, 0x0038BDF8);
    disp.fill(x + 6, y + 34, 42, 6, 0x00CBD5E1);
    draw_text(disp, x + 6, y + 59, "Laptop [L]", 0x00FFFFFF);
}

fn draw_icon_calc(disp: &Display, x: u32, y: u32) {
    disp.round_card(x, y, 54, 54, 0x002563EB, 0x0060A5FA);
    disp.fill(x + 10, y + 10, 34, 12, 0x000F172A);
    disp.fill(x + 28, y + 13, 12, 6, 0x0034D399);
    for r in 0..3 {
        for c in 0..3 {
            disp.fill(x + 10 + c * 9, y + 26 + r * 7, 7, 5, 0x003B82F6);
        }
        disp.fill(x + 37, y + 26 + r * 7, 7, 5, 0x00F59E0B);
    }
    draw_text(disp, x + 10, y + 59, "Calc [C]", 0x00FFFFFF);
}

fn draw_icon_settings(disp: &Display, x: u32, y: u32) {
    disp.round_card(x, y, 54, 54, 0x00475569, 0x0094A3B8);
    let cx = x + 27;
    let cy = y + 25;
    disp.fill(cx - 3, cy - 13, 6, 26, 0x00E2E8F0);
    disp.fill(cx - 13, cy - 3, 26, 6, 0x00E2E8F0);
    disp.fill(cx - 9, cy - 9, 18, 18, 0x00E2E8F0);
    disp.fill(cx - 4, cy - 4, 8, 8, 0x00334155);
    draw_text(disp, x + 2, y + 59, "Settings [S]", 0x00FFFFFF);
}

fn draw_icon_research(disp: &Display, x: u32, y: u32) {
    disp.round_card(x, y, 54, 54, 0x007C3AED, 0x00A78BFA);
    disp.fill(x + 12, y + 10, 30, 32, 0x00F8FAFC);
    disp.fill(x + 16, y + 15, 22, 3, 0x007C3AED);
    disp.fill(x + 16, y + 21, 16, 2, 0x0094A3B8);
    disp.fill(x + 16, y + 26, 20, 2, 0x0094A3B8);
    disp.fill(x + 16, y + 31, 12, 2, 0x0094A3B8);
    draw_text(disp, x + 2, y + 59, "Research [R]", 0x00FFFFFF);
}

fn draw_icon_google(disp: &Display, x: u32, y: u32) {
    disp.round_card(x, y, 54, 54, 0x00F8FAFC, 0x003B82F6);
    // Chrome/Google 4-color arcs around white center
    disp.fill(x + 15, y + 11, 24, 6, 0x00EA4335); // Red top
    disp.fill(x + 11, y + 17, 6, 20, 0x00FBBC05); // Yellow left
    disp.fill(x + 15, y + 37, 22, 6, 0x0034A853); // Green bottom
    disp.fill(x + 28, y + 24, 15, 6, 0x004285F4); // Blue bar
    disp.fill(x + 37, y + 24, 6, 15, 0x004285F4); // Blue right stem
    draw_text(disp, x + 4, y + 59, "Google [G]", 0x00FACC15);
}

// ==========================================
// 6. MOUSE CURSOR
// ==========================================

fn draw_mouse(disp: &Display, x: u32, y: u32) {
    let mask: [&str; 16] = [
        "X               ",
        "XX              ",
        "X.X             ",
        "X..X            ",
        "X...X           ",
        "X....X          ",
        "X.....X         ",
        "X......X        ",
        "X.......X       ",
        "X.....XXXX      ",
        "X..X..X         ",
        "X.X X..X        ",
        "XX   X..X       ",
        "X     XX        ",
        "                ",
        "                ",
    ];

    for r in 0..16 {
        let line = mask[r].as_bytes();
        for c in 0..16 {
            let px = x + c as u32;
            let py = y + r as u32;
            if line[c] == b'X' {
                disp.pixel(px, py, 0x00000000);
            } else if line[c] == b'.' {
                disp.pixel(px, py, 0x00FFFFFF);
            }
        }
    }
}

pub struct MouseCursorBuffer {
    pub saved_pixels: [u32; 256],
    pub saved_x: u32,
    pub saved_y: u32,
    pub has_saved: bool,
}

impl MouseCursorBuffer {
    pub const fn new() -> Self {
        Self {
            saved_pixels: [0; 256],
            saved_x: 0,
            saved_y: 0,
            has_saved: false,
        }
    }

    pub fn restore(&mut self, disp: &Display) {
        if self.has_saved {
            for r in 0..16 {
                for c in 0..16 {
                    disp.pixel(self.saved_x + c as u32, self.saved_y + r as u32, self.saved_pixels[r * 16 + c]);
                }
            }
            self.has_saved = false;
        }
    }

    pub fn draw(&mut self, disp: &Display, x: u32, y: u32) {
        self.restore(disp);
        for r in 0..16 {
            for c in 0..16 {
                self.saved_pixels[r * 16 + c] = disp.get_pixel(x + c as u32, y + r as u32);
            }
        }
        self.saved_x = x;
        self.saved_y = y;
        self.has_saved = true;
        draw_mouse(disp, x, y);
    }
}

// ==========================================
// 7. MASTER WORKSTATION RENDERING
// ==========================================

#[derive(Clone, Copy)]
pub struct OsState {
    pub screen_width: u32,
    pub screen_height: u32,
    pub active_app: u16,        // 0 = Desktop, 1 = Laptop, 2 = Wi-Fi, 3 = Calc, 4 = Terminal, 5 = Settings, 6 = Research, 7 = Google
    pub mouse_x: u32,
    pub mouse_y: u32,
    pub wifi_connected: bool,
    pub wifi_hotspot_id: u8,
    pub start_menu_open: bool,
    pub theme_mode: u8,
    pub time_str: [u8; 12],
    pub time_len: usize,
    pub date_str: [u8; 12],
    pub date_len: usize,
    pub last_minute: u8,
}

fn click_at(state: &mut OsState, calc: &mut CalculatorState, google: &mut GoogleBrowserState) -> bool {
    let x = state.mouse_x;
    let y = state.mouse_y;

    let (wx, wy, ww, _wh) = app_window_rect(state.screen_width, state.screen_height, state.active_app);

    // Check Start Menu Items if Start Menu is open
    if state.start_menu_open {
        let sx = 12;
        let sy = if state.screen_height > 390 { state.screen_height - 390 } else { 40 };
        if x >= sx + 10 && x <= sx + 320 && y >= sy + 96 && y < sy + 278 {
            let row = (y - (sy + 96)) / 26;
            let app_ids = [b'1', b'2', b'3', b'4', b'5', b'6', b'7'];
            if (row as usize) < app_ids.len() {
                state.active_app = app_ids[row as usize] as u16;
                state.start_menu_open = false;
                return true;
            }
        }
    }

    // Check Window Close Button [X]
    if state.active_app != 0 {
        if x >= wx + ww - 30 && x <= wx + ww && y >= wy && y <= wy + 32 {
            state.active_app = 0;
            return true;
        }
    }

    // Check Google Chrome Multi-Tab Browser Clicks
    if state.active_app == '7' as u16 {
        // 1. Tab Strip (wy + 4 ..= wy + 34)
        if y >= wy + 4 && y <= wy + 34 {
            for i in 0..google.tab_count {
                let tx = wx + 10 + i as u32 * 136;
                if x >= tx + 114 && x <= tx + 132 {
                    google.close_tab(i);
                    return true;
                } else if x >= tx && x <= tx + 113 {
                    google.switch_tab(i);
                    return true;
                }
            }
            let new_x = wx + 10 + google.tab_count as u32 * 136;
            if google.tab_count < CHROME_MAX_TABS && x >= new_x && x <= new_x + 28 {
                google.new_tab();
                return true;
            }
        }

        // 2. Navigation Toolbar & Omnibox (wy + 38 ..= wy + 68)
        if y >= wy + 38 && y <= wy + 68 {
            if x >= wx + 12 && x <= wx + 38 {
                google.go_back();
                return true;
            } else if x >= wx + 42 && x <= wx + 68 {
                google.go_forward();
                return true;
            } else if x >= wx + 72 && x <= wx + 98 {
                // Reload current page
                let cur_site = google.tab().page;
                google.open_site(cur_site);
                return true;
            } else if x >= wx + 102 && x <= wx + 128 {
                google.go_home();
                return true;
            } else if x >= wx + 134 && x <= wx + ww - 166 {
                google.set_focus(ChromeFocus::UrlBar);
                return true;
            } else if x >= wx + ww - 162 && x <= wx + ww - 134 {
                google.bookmarked_flash = !google.bookmarked_flash;
                return true;
            } else if x >= wx + ww - 130 && x <= wx + ww - 12 {
                if !state.wifi_connected {
                    state.wifi_connected = true;
                    if state.wifi_hotspot_id == 0 {
                        state.wifi_hotspot_id = 1;
                    }
                } else {
                    google.account_popup = !google.account_popup;
                }
                return true;
            }
        }

        // 3. Bookmarks Bar (wy + 72 ..= wy + 96)
        if y >= wy + 72 && y <= wy + 96 {
            for b in 0..7u32 {
                let bx = wx + 12 + b * 88;
                if x >= bx && x <= bx + 82 {
                    match b {
                        0 => google.go_home(),
                        1 => google.open_site(GooglePage::Gmail),
                        2 => google.open_site(GooglePage::YouTube),
                        3 => google.open_site(GooglePage::GitHub),
                        4 => {
                            google.set_and_search(b"Micro-OS");
                            google.tab_mut().filter_tab = 1;
                        }
                        5 => google.open_site(GooglePage::Maps),
                        _ => google.open_site(GooglePage::History),
                    }
                    return true;
                }
            }
        }

        // 4. Offline Dino Recovery
        if !state.wifi_connected {
            let cx = wx + (ww - 460) / 2;
            if x >= cx + 120 && x <= cx + 340 && y >= wy + 290 && y <= wy + 328 {
                state.wifi_connected = true;
                if state.wifi_hotspot_id == 0 {
                    state.wifi_hotspot_id = 1;
                }
                return true;
            } else if x >= cx + 120 && x <= cx + 340 && y >= wy + 338 && y <= wy + 374 {
                state.active_app = '2' as u16;
                return true;
            }
        } else {
            let page = google.tab().page;
            match page {
                GooglePage::Home => {
                    // Top-right Gmail / Images / Account
                    if y >= wy + 106 && y <= wy + 134 {
                        if x >= wx + ww - 180 && x <= wx + ww - 126 {
                            google.open_site(GooglePage::Gmail);
                            return true;
                        } else if x >= wx + ww - 120 && x <= wx + ww - 60 {
                            google.set_and_search(b"Micro-OS");
                            google.tab_mut().filter_tab = 1;
                            return true;
                        } else if x >= wx + ww - 54 && x <= wx + ww - 16 {
                            google.account_popup = !google.account_popup;
                            return true;
                        }
                    }
                    // Search Box focus & Clear [X]
                    let sx = wx + (ww - 468) / 2;
                    if x >= sx && x <= sx + 468 && y >= wy + 194 && y <= wy + 232 {
                        if x >= sx + 434 && google.tab().query_len > 0 {
                            google.tab_mut().query_len = 0;
                        }
                        google.set_focus(ChromeFocus::SearchBox);
                        return true;
                    }
                    // [Google Search] & [I'm Feeling Lucky]
                    let mid = wx + ww / 2;
                    if y >= wy + 244 && y <= wy + 276 {
                        if x >= mid - 156 && x <= mid - 10 {
                            if google.tab().query_len == 0 {
                                google.set_and_search(b"Micro-OS");
                            } else {
                                google.execute_search();
                            }
                            return true;
                        } else if x >= mid + 8 && x <= mid + 168 {
                            let lucky: [&[u8]; 6] = [
                                b"Yeddula Vyshnavi",
                                b"Weather Bengaluru",
                                b"JAIN University",
                                b"Micro-OS Rust",
                                b"GitHub Micro-OS",
                                b"25 * 4",
                            ];
                            let pick = lucky[(google.search_count as usize) % lucky.len()];
                            google.set_and_search(pick);
                            return true;
                        }
                    }
                    // 8 Quick Dial Shortcuts (2 rows x 4 cols)
                    let gx = wx + (ww - 612) / 2;
                    for r in 0..2u32 {
                        let by = wy + 306 + r * 60;
                        for c in 0..4u32 {
                            let bx = gx + c * 156;
                            if x >= bx && x <= bx + 144 && y >= by && y <= by + 48 {
                                match (r, c) {
                                    (0, 0) => google.set_and_search(b"JAIN University"),
                                    (0, 1) => google.open_site(GooglePage::Gmail),
                                    (0, 2) => google.open_site(GooglePage::YouTube),
                                    (0, 3) => google.open_site(GooglePage::GitHub),
                                    (1, 0) => google.set_and_search(b"Weather Bengaluru"),
                                    (1, 1) => google.open_site(GooglePage::Maps),
                                    (1, 2) => google.set_and_search(b"Micro-OS Rust"),
                                    _ => google.set_and_search(b"Yeddula Vyshnavi"),
                                }
                                return true;
                            }
                        }
                    }
                }
                GooglePage::Results => {
                    if y >= wy + 108 && y <= wy + 138 {
                        if x >= wx + 18 && x <= wx + 74 {
                            google.go_home();
                            return true;
                        } else if x >= wx + 82 && x <= wx + ww - 104 {
                            if x >= wx + ww - 134 && google.tab().query_len > 0 {
                                google.tab_mut().query_len = 0;
                            }
                            google.set_focus(ChromeFocus::SearchBox);
                            return true;
                        } else if x >= wx + ww - 98 && x <= wx + ww - 20 {
                            google.execute_search();
                            return true;
                        }
                    }
                    // Filter Tabs (All, Images, News, Academic)
                    if y >= wy + 144 && y <= wy + 168 {
                        if x >= wx + 24 && x <= wx + 84 {
                            google.tab_mut().filter_tab = 0;
                            return true;
                        } else if x >= wx + 92 && x <= wx + 172 {
                            google.tab_mut().filter_tab = 1;
                            return true;
                        } else if x >= wx + 180 && x <= wx + 250 {
                            google.tab_mut().filter_tab = 2;
                            return true;
                        } else if x >= wx + 258 && x <= wx + 358 {
                            google.tab_mut().filter_tab = 3;
                            return true;
                        }
                    }
                    if google.tab().filter_tab == 1 {
                        let card_w = (ww - 72) / 3;
                        for r in 0..2u32 {
                            let iy = wy + 178 + r * 128;
                            for c in 0..3u32 {
                                let ix = wx + 24 + c * (card_w + 12);
                                if x >= ix && x <= ix + card_w && y >= iy && y <= iy + 114 {
                                    google.open_site(GooglePage::Reader(c as u8));
                                    return true;
                                }
                            }
                        }
                    } else {
                        for idx in 0..3u32 {
                            let cy = wy + 242 + idx * 66;
                            if x >= wx + 24 && x <= wx + ww - 24 && y >= cy && y <= cy + 60 {
                                google.open_site(GooglePage::Reader(idx as u8));
                                return true;
                            }
                        }
                    }
                }
                GooglePage::Reader(_) => {
                    if y >= wy + 110 && y <= wy + 136 {
                        if x >= wx + 22 && x <= wx + 210 {
                            google.open_site(GooglePage::Results);
                            return true;
                        } else if x >= wx + 224 && x <= wx + 364 {
                            google.go_home();
                            return true;
                        }
                    }
                }
                GooglePage::Gmail => {
                    for r in 0..4u32 {
                        let ey = wy + 150 + r * 36;
                        if x >= wx + 22 && x <= wx + ww - 22 && y >= ey && y <= ey + 32 {
                            google.tab_mut().sub_id = r as u8;
                            return true;
                        }
                    }
                }
                GooglePage::YouTube => {
                    if x >= wx + 32 && x <= wx + 184 && y >= wy + 276 && y <= wy + 306 {
                        let p = !google.tab().yt_playing;
                        google.tab_mut().yt_playing = p;
                        return true;
                    }
                    let qw = (ww - 56) / 2;
                    for i in 0..4u32 {
                        let r = i / 2;
                        let c = i % 2;
                        let qx = wx + 22 + c * (qw + 12);
                        let qy = wy + 332 + r * 56;
                        if x >= qx && x <= qx + qw && y >= qy && y <= qy + 48 {
                            let t = google.tab_mut();
                            t.sub_id = i as u8;
                            t.yt_playing = true;
                            return true;
                        }
                    }
                }
                GooglePage::GitHub => {
                    for r in 0..4u32 {
                        let fy = wy + 168 + r * 34;
                        if x >= wx + 22 && x <= wx + ww - 22 && y >= fy && y <= fy + 30 {
                            google.tab_mut().sub_id = r as u8;
                            return true;
                        }
                    }
                }
                GooglePage::Maps => {
                    if y >= wy + 112 && y <= wy + 138 {
                        for i in 0..3u32 {
                            let px = wx + 22 + i * 165;
                            if x >= px && x <= px + 156 {
                                google.tab_mut().sub_id = i as u8;
                                return true;
                            }
                        }
                        if x >= wx + ww - 90 && x <= wx + ww - 58 {
                            let z = google.tab().map_zoom;
                            if z < 3 { google.tab_mut().map_zoom = z + 1; }
                            return true;
                        } else if x >= wx + ww - 54 && x <= wx + ww - 22 {
                            let z = google.tab().map_zoom;
                            if z > 1 { google.tab_mut().map_zoom = z - 1; }
                            return true;
                        }
                    }
                }
                GooglePage::History => {
                    let count = google.tab().history_count;
                    for r in 0..count {
                        let hy = wy + 160 + r as u32 * 40;
                        if x >= wx + 22 && x <= wx + ww - 22 && y >= hy && y <= hy + 34 {
                            let target_page = google.tab().history_pages[r];
                            let target_q = google.tab().history_queries[r];
                            let target_l = google.tab().history_lens[r];
                            let t = google.tab_mut();
                            t.page = target_page;
                            t.active_query_buf = target_q;
                            t.active_query_len = target_l;
                            t.query_buf = target_q;
                            t.query_len = target_l;
                            t.history_pos = r;
                            t.sync_url_from_site();
                            return true;
                        }
                    }
                }
            }
        }
    }

    // Check Calculator On-Screen Buttons if Calculator is open
    if state.active_app == '3' as u16 {
        // Keypad grid starts at (wx + 45, wy + 130)
        for r in 0..4 {
            for c in 0..4 {
                let bx = wx + 45 + c * 135;
                let by = wy + 130 + r * 62;
                if x >= bx && x <= bx + 120 && y >= by && y <= by + 52 {
                    match (r, c) {
                        (0, 0) => calc.input_digit(7),
                        (0, 1) => calc.input_digit(8),
                        (0, 2) => calc.input_digit(9),
                        (0, 3) => calc.input_op(b'/'),
                        (1, 0) => calc.input_digit(4),
                        (1, 1) => calc.input_digit(5),
                        (1, 2) => calc.input_digit(6),
                        (1, 3) => calc.input_op(b'*'),
                        (2, 0) => calc.input_digit(1),
                        (2, 1) => calc.input_digit(2),
                        (2, 2) => calc.input_digit(3),
                        (2, 3) => calc.input_op(b'-'),
                        (3, 0) => calc.input_digit(0),
                        (3, 1) => calc.clear(),
                        (3, 2) => calc.calculate(),
                        (3, 3) => calc.input_op(b'+'),
                        _ => {}
                    }
                    return true;
                }
            }
        }
    }

    // Check Wi-Fi Center Cards if Wi-Fi Center is open
    if state.active_app == '2' as u16 {
        // Top status card (toggle connect/disconnect)
        if x >= wx + 32 && x <= wx + 32 + 538 && y >= wy + 60 && y <= wy + 60 + 38 {
            state.wifi_connected = !state.wifi_connected;
            return true;
        }
        // Card 1: Jain_Student
        if x >= wx + 32 && x <= wx + 32 + 538 && y >= wy + 128 && y <= wy + 128 + 38 {
            state.wifi_connected = true;
            state.wifi_hotspot_id = 1;
            return true;
        }
        // Card 2: Vyshuuu
        if x >= wx + 32 && x <= wx + 32 + 538 && y >= wy + 172 && y <= wy + 172 + 38 {
            state.wifi_connected = true;
            state.wifi_hotspot_id = 2;
            return true;
        }
        // Card 3: FET - Students
        if x >= wx + 32 && x <= wx + 32 + 538 && y >= wy + 216 && y <= wy + 216 + 38 {
            state.wifi_connected = true;
            state.wifi_hotspot_id = 3;
            return true;
        }
        // Card 4: Sammi's iPhone
        if x >= wx + 32 && x <= wx + 32 + 538 && y >= wy + 260 && y <= wy + 260 + 38 {
            state.wifi_connected = true;
            state.wifi_hotspot_id = 4;
            return true;
        }
    }

    // Check Desktop Icons
    if x >= 26 && x <= 80 {
        if y >= 32 && y <= 86 {
            state.active_app = '4' as u16; // Terminal
            return true;
        } else if y >= 107 && y <= 161 {
            state.active_app = '2' as u16; // Wi-Fi
            return true;
        } else if y >= 182 && y <= 236 {
            state.active_app = '1' as u16; // Laptop
            return true;
        } else if y >= 257 && y <= 311 {
            state.active_app = '3' as u16; // Calc
            return true;
        } else if y >= 332 && y <= 386 {
            state.active_app = '5' as u16; // Settings
            return true;
        } else if y >= 407 && y <= 461 {
            state.active_app = '6' as u16; // Research
            return true;
        } else if y >= 482 && y <= 536 {
            state.active_app = '7' as u16; // Google
            return true;
        }
    }

    // Check Start Button & Taskbar Pinned Icons (Bottom bar)
    let ty = state.screen_height - 48;
    if y >= ty {
        if x >= 12 && x <= 100 {
            state.start_menu_open = !state.start_menu_open;
            return true;
        }
        // Taskbar Search Box opens Google Search directly!
        if x >= 110 && x <= 315 {
            state.active_app = '7' as u16;
            state.start_menu_open = false;
            return true;
        }
        let icons_x = if state.screen_width > 500 { (state.screen_width - 200) / 2 } else { 330 };
        if x >= icons_x && x <= icons_x + 25 {
            state.active_app = '4' as u16; // Terminal
            state.start_menu_open = false;
            return true;
        } else if x >= icons_x + 30 && x <= icons_x + 55 {
            state.active_app = '2' as u16; // Wi-Fi
            state.start_menu_open = false;
            return true;
        } else if x >= icons_x + 60 && x <= icons_x + 85 {
            state.active_app = '1' as u16; // Laptop
            state.start_menu_open = false;
            return true;
        } else if x >= icons_x + 90 && x <= icons_x + 115 {
            state.active_app = '3' as u16; // Calc
            state.start_menu_open = false;
            return true;
        } else if x >= icons_x + 120 && x <= icons_x + 145 {
            state.active_app = '5' as u16; // Settings
            state.start_menu_open = false;
            return true;
        } else if x >= icons_x + 150 && x <= icons_x + 175 {
            state.active_app = '6' as u16; // Research
            state.start_menu_open = false;
            return true;
        } else if x >= icons_x + 180 && x <= icons_x + 205 {
            state.active_app = '7' as u16; // Google
            state.start_menu_open = false;
            return true;
        }
    }

    false
}

fn draw_google_wordmark(disp: &Display, x: u32, y: u32, large: bool) {
    let letters: [(&str, u32); 6] = [
        ("G", 0x004285F4),
        ("o", 0x00EA4335),
        ("o", 0x00FBBC05),
        ("g", 0x004285F4),
        ("l", 0x0034A853),
        ("e", 0x00EA4335),
    ];
    let step = if large { 16 } else { 8 };
    for i in 0..6 {
        let (ch, col) = letters[i];
        if large {
            draw_text_large(disp, x + i as u32 * step, y, ch, col);
        } else {
            draw_text(disp, x + i as u32 * step, y, ch, col);
        }
    }
}

fn render_chrome_gmail(disp: &Display, tab: &ChromeTab, wx: u32, wy: u32, ww: u32, wh: u32) {
    disp.fill(wx + 12, wy + 104, ww - 24, 34, 0x00FFFFFF);
    disp.fill(wx + 18, wy + 111, 24, 20, 0x00EA4335);
    draw_text(disp, wx + 26, wy + 113, "M", 0x00FFFFFF);
    draw_text(disp, wx + 50, wy + 113, "Gmail - Inbox (4)", 0x000F172A);
    draw_text(disp, wx + ww - 295, wy + 113, "vyshnavi294@jainuniversity.ac.in", 0x00475569);

    let senders = ["JAIN FET OS Lab", "GitHub Actions", "Hugging Face Hub", "VyshOS Kernel"];
    let subjects = [
        "25PCCS201 Assessment & Practical Submission Approved",
        "[YVyshnavi/Micro-OS] Push verified on branch main",
        "vyshnavi511/Micro-OS bootable ISO (4.55 MB) live",
        "Hardware Wi-Fi 6 & UEFI RTC Telemetry Active",
    ];
    let bodies: [[&str; 4]; 4] = [
        [
            "From: School of CSE, JAIN (Deemed-to-be University), FET",
            "Dear Yeddula Vyshnavi (USN: 25BTRCL294, Section E),",
            "Your 25PCCS201 Operating Systems project (Micro-OS) & Workload",
            "Scheduler reports (CA-3, CA-4, CA-5) are verified on file.",
        ],
        [
            "From: notifications@github.com",
            "Repository: https://github.com/YVyshnavi/Micro-OS (main)",
            "Cargo build --target x86_64-unknown-uefi passed cleanly.",
            "Bootable Micro-OS.iso and src/main.rs updated successfully.",
        ],
        [
            "From: noreply@huggingface.co",
            "Model Repository: https://huggingface.co/vyshnavi511/Micro-OS",
            "Your 4.55 MB UEFI El Torito ISO and documentation files",
            "are published and ready for VirtualBox / QEMU / Rufus.",
        ],
        [
            "From: VyshOS Microkernel Telemetry",
            "Platform: x86_64 bare-metal #![no_std] Rust UEFI OS",
            "Active Wi-Fi: Intel AX203 | Graphics: Linear 32bpp GOP",
            "Tip: Use Google Chrome tabs or Terminal [T] anytime!",
        ],
    ];

    for r in 0..4usize {
        let ey = wy + 150 + r as u32 * 36;
        let sel = tab.sub_id as usize == r;
        let bg = if sel { 0x00EFF6FF } else { 0x00FFFFFF };
        let bd = if sel { 0x003B82F6 } else { 0x00CBD5E1 };
        disp.round_card(wx + 22, ey, ww - 44, 32, bg, bd);
        draw_text(disp, wx + 32, ey + 8, senders[r], 0x000F172A);
        draw_text(disp, wx + 188, ey + 8, subjects[r], 0x001D4ED8);
    }

    let sel = (tab.sub_id as usize) % 4;
    let body_y = wy + 302;
    let body_h = if wy + wh - 28 > body_y { wy + wh - 28 - body_y } else { 110 };
    disp.round_card(wx + 22, body_y, ww - 44, body_h, 0x00FFFFFF, 0x0094A3B8);
    draw_text(disp, wx + 34, body_y + 12, subjects[sel], 0x000F172A);
    disp.fill(wx + 34, body_y + 34, ww - 68, 1, 0x00CBD5E1);
    for l in 0..4 {
        draw_text(disp, wx + 34, body_y + 46 + l as u32 * 24, bodies[sel][l], 0x00334155);
    }
}

fn render_chrome_youtube(disp: &Display, tab: &ChromeTab, wx: u32, wy: u32, ww: u32) {
    disp.fill(wx + 12, wy + 104, ww - 24, 34, 0x00FFFFFF);
    disp.round_card(wx + 20, wy + 109, 34, 24, 0x00DC2626, 0x00991B1B);
    draw_text(disp, wx + 33, wy + 114, ">", 0x00FFFFFF);
    draw_text(disp, wx + 62, wy + 114, "YouTube - Micro-OS Channel", 0x000F172A);

    let vids = [
        ("Micro-OS Booting on VirtualBox UEFI (Live Demo)", "Vyshnavi OS Lab | 12K views"),
        ("Writing a Bare-Metal Kernel in Rust (#![no_std])", "Systems Dev | 45K views"),
        ("Workload-Aware CPU Scheduling: SJF vs FCFS", "JAIN FET 25PCCS201 | 8.4K views"),
        ("How DNS 8.8.8.8 & 802.11 Wi-Fi Stacks Work", "Network Lab | 19K views"),
    ];
    let sel = (tab.sub_id as usize) % 4;

    // Video Player Box (wy + 144 .. wy + 314)
    disp.round_card(wx + 22, wy + 144, ww - 44, 170, 0x000F172A, 0x00334155);
    if tab.yt_playing {
        disp.fill(wx + 42, wy + 160, ww - 84, 96, 0x001E293B);
        draw_text_large(disp, wx + 60, wy + 184, "PLAYING VIDEO...", 0x0034D399);
        draw_text(disp, wx + 60, wy + 226, vids[sel].0, 0x00FFFFFF);
    } else {
        disp.fill(wx + 42, wy + 160, ww - 84, 96, 0x00111827);
        draw_text_large(disp, wx + 60, wy + 184, "READY TO WATCH", 0x00FACC15);
        draw_text(disp, wx + 60, wy + 226, vids[sel].0, 0x00CBD5E1);
    }

    // Play/Pause Button & Progress Bar
    let btn_col = if tab.yt_playing { 0x00EF4444 } else { 0x0016A34A };
    disp.round_card(wx + 32, wy + 276, 152, 28, btn_col, 0x00FFFFFF);
    draw_text(disp, wx + 48, wy + 282, if tab.yt_playing { "|| Pause Video" } else { "> Play Video" }, 0x00FFFFFF);

    disp.fill(wx + 200, wy + 287, ww - 240, 6, 0x00334155);
    disp.fill(wx + 200, wy + 287, if tab.yt_playing { (ww - 240) * 2 / 3 } else { 60 }, 6, 0x00EF4444);

    // 4 Queue Cards (2x2 grid)
    let qw = (ww - 56) / 2;
    for i in 0..4usize {
        let r = i / 2;
        let c = i % 2;
        let qx = wx + 22 + c as u32 * (qw + 12);
        let qy = wy + 332 + r as u32 * 56;
        let bg = if sel == i { 0x00EFF6FF } else { 0x00FFFFFF };
        let bd = if sel == i { 0x00DC2626 } else { 0x00CBD5E1 };
        disp.round_card(qx, qy, qw, 48, bg, bd);
        disp.fill(qx, qy, 6, 48, 0x00DC2626);
        let max_t = ((qw - 22) / 8) as usize;
        let tlen = if vids[i].0.len() > max_t { max_t } else { vids[i].0.len() };
        draw_text(disp, qx + 12, qy + 8, &vids[i].0[..tlen], 0x000F172A);
        draw_text(disp, qx + 12, qy + 26, vids[i].1, 0x0064748B);
    }
}

fn render_chrome_github(disp: &Display, tab: &ChromeTab, wx: u32, wy: u32, ww: u32, wh: u32) {
    disp.round_card(wx + 22, wy + 108, ww - 44, 48, 0x000F172A, 0x00334155);
    draw_text(disp, wx + 34, wy + 116, "YVyshnavi / Micro-OS  [Public | MIT | Rust UEFI]", 0x0038BDF8);
    draw_text(disp, wx + 34, wy + 134, "github.com/YVyshnavi/Micro-OS   |  Branch: main", 0x0034D399);

    let files = [
        ("src/main.rs", "Bare-metal UEFI kernel + Google Chrome & OS apps"),
        ("build_iso.py", "UEFI El Torito + FAT16 hybrid Micro-OS.iso builder"),
        ("Micro-OS.iso", "4.55 MB Bootable ISO (VirtualBox / QEMU / Rufus)"),
        ("README.md", "Academic docs, CA-3/CA-4/CA-5 reports & run guide"),
    ];
    let details: [[&str; 4]; 4] = [
        [
            "File: src/main.rs (Rust #![no_std], target x86_64-unknown-uefi)",
            "Implements UEFI GOP 1080p framebuffer, 8x16 font, PS/2 mouse,",
            "Chrome browser, Terminal (vysh-sh), Calculator, Wi-Fi & Research.",
            "Status: Compiled with zero warnings into BOOTX64.EFI.",
        ],
        [
            "File: build_iso.py (Automated UEFI Hybrid ISO Builder)",
            "Constructs a strict 8092-cluster FAT16 EFI partition (efi.img)",
            "and bundles /EFI/BOOT/BOOTX64.EFI using xorriso El Torito.",
            "Compatible with Oracle VirtualBox, VMware, QEMU, and USB drives.",
        ],
        [
            "Artifact: Micro-OS.iso (4.55 MB) + ISO/Micro-OS.iso",
            "Verified booting straight to desktop in Oracle VirtualBox.",
            "Also mirrored live on Hugging Face: vyshnavi511/Micro-OS.",
            "SHA-synced with latest Google Chrome browser update.",
        ],
        [
            "Author: Yeddula Vyshnavi | USN: 25BTRCL294 (Section E)",
            "Institution: JAIN (Deemed-to-be University), FET Campus",
            "Course: 25PCCS201 - Operating Systems",
            "Includes Linux Lab, Investigation, Design & Research PDFs.",
        ],
    ];

    for r in 0..4usize {
        let fy = wy + 168 + r as u32 * 34;
        let sel = (tab.sub_id as usize) % 4 == r;
        let bg = if sel { 0x00EFF6FF } else { 0x00FFFFFF };
        let bd = if sel { 0x003B82F6 } else { 0x00CBD5E1 };
        disp.round_card(wx + 22, fy, ww - 44, 30, bg, bd);
        draw_text(disp, wx + 34, fy + 8, files[r].0, 0x001D4ED8);
        draw_text(disp, wx + 180, fy + 8, files[r].1, 0x00475569);
    }

    let sel = (tab.sub_id as usize) % 4;
    let py = wy + 312;
    let ph = if wy + wh - 28 > py { wy + wh - 28 - py } else { 100 };
    disp.round_card(wx + 22, py, ww - 44, ph, 0x00FFFFFF, 0x0094A3B8);
    draw_text(disp, wx + 34, py + 10, "Repository File Inspector:", 0x000F172A);
    for l in 0..4 {
        draw_text(disp, wx + 34, py + 34 + l as u32 * 22, details[sel][l], 0x00334155);
    }
}

fn render_chrome_maps(disp: &Display, tab: &ChromeTab, wx: u32, wy: u32, ww: u32, wh: u32) {
    let places = ["[1] JAIN FET", "[2] Bengaluru", "[3] Tech Park"];
    for i in 0..3usize {
        let sel = (tab.sub_id as usize) % 3 == i;
        let bg = if sel { 0x001A73E8 } else { 0x00FFFFFF };
        let fg = if sel { 0x00FFFFFF } else { 0x000F172A };
        disp.round_card(wx + 22 + i as u32 * 165, wy + 112, 156, 26, bg, 0x0094A3B8);
        draw_text(disp, wx + 34 + i as u32 * 165, wy + 118, places[i], fg);
    }
    disp.round_card(wx + ww - 90, wy + 112, 32, 26, 0x00FFFFFF, 0x0094A3B8);
    draw_text(disp, wx + ww - 78, wy + 118, "+", 0x000F172A);
    disp.round_card(wx + ww - 54, wy + 112, 32, 26, 0x00FFFFFF, 0x0094A3B8);
    draw_text(disp, wx + ww - 42, wy + 118, "-", 0x000F172A);

    // Map Canvas
    let mh = if wy + wh - 30 > wy + 148 { wy + wh - 30 - (wy + 148) } else { 260 };
    disp.round_card(wx + 22, wy + 148, ww - 44, mh, 0x00DCFCE7, 0x0094A3B8);
    // Roads & River Grid scaled by zoom
    let step = (tab.map_zoom as u32) * 32;
    for k in 1..6u32 {
        let rx = wx + 22 + k * step;
        if rx < wx + ww - 30 {
            disp.fill(rx, wy + 149, 4, mh - 2, 0x00F8FAFC);
        }
        let ry = wy + 148 + k * 42;
        if ry < wy + 148 + mh - 10 {
            disp.fill(wx + 23, ry, ww - 46, 4, 0x00FDE68A);
        }
    }
    // Pin Markers
    let pin_pos = [(140u32, 140u32), (320, 80), (460, 170)];
    let sel = (tab.sub_id as usize) % 3;
    for i in 0..3usize {
        let px = wx + 22 + pin_pos[i].0;
        let py = wy + 148 + pin_pos[i].1;
        let col = if sel == i { 0x00DC2626 } else { 0x002563EB };
        disp.round_card(px, py, 16, 16, col, 0x00FFFFFF);
        draw_text(disp, px + 22, py, places[i], 0x000F172A);
    }
    let info = match sel {
        0 => "Pin: JAIN (Deemed-to-be University) FET Global Campus, Kanakapura Rd",
        1 => "Pin: Bengaluru City Center (12.9716 N, 77.5946 E) - 24 C Partly Cloudy",
        _ => "Pin: Bengaluru IT Corridor & Electronic City Expressway",
    };
    disp.fill(wx + 26, wy + 148 + mh - 32, ww - 52, 26, 0x00FFFFFF);
    draw_text(disp, wx + 36, wy + 148 + mh - 26, info, 0x000F172A);
}

fn render_chrome_history(disp: &Display, tab: &ChromeTab, wx: u32, wy: u32, ww: u32) {
    disp.fill(wx + 12, wy + 104, ww - 24, 34, 0x00FFFFFF);
    draw_text(disp, wx + 24, wy + 114, "Chrome Browsing History (Click any entry to revisit):", 0x000F172A);

    for r in 0..tab.history_count {
        let hy = wy + 160 + r as u32 * 40;
        let sel = tab.history_pos == r;
        let bg = if sel { 0x00EFF6FF } else { 0x00FFFFFF };
        let bd = if sel { 0x003B82F6 } else { 0x00CBD5E1 };
        disp.round_card(wx + 22, hy, ww - 44, 34, bg, bd);
        let label = match tab.history_pages[r] {
            GooglePage::Home => "https://www.google.com  (Google Chrome Home)",
            GooglePage::Gmail => "https://mail.google.com  (Gmail Inbox)",
            GooglePage::YouTube => "https://www.youtube.com  (YouTube Channel)",
            GooglePage::GitHub => "https://github.com/YVyshnavi/Micro-OS",
            GooglePage::Maps => "https://maps.google.com  (Bengaluru & JAIN FET)",
            GooglePage::History => "chrome://history",
            GooglePage::Results | GooglePage::Reader(_) => "https://www.google.com/search?q=",
        };
        draw_text(disp, wx + 34, hy + 10, label, 0x001D4ED8);
        if matches!(tab.history_pages[r], GooglePage::Results | GooglePage::Reader(_)) {
            let ql = if tab.history_lens[r] > 28 { 28 } else { tab.history_lens[r] };
            if let Ok(q) = core::str::from_utf8(&tab.history_queries[r][..ql]) {
                draw_text(disp, wx + 292, hy + 10, q, 0x000F172A);
            }
        }
    }
}

fn render_google_app(
    disp: &Display,
    state: &OsState,
    google: &GoogleBrowserState,
    wx: u32,
    wy: u32,
    ww: u32,
    wh: u32,
) {
    let tab = google.tab();

    // 1. Multi-Tab Chrome Strip (wy + 4 .. wy + 34)
    for i in 0..google.tab_count {
        let tx = wx + 10 + i as u32 * 136;
        let active = i == google.cur_tab;
        let bg = if active { 0x000F172A } else { 0x00334155 };
        let bd = if active { 0x0038BDF8 } else { 0x00475569 };
        disp.round_card(tx, wy + 5, 132, 28, bg, bd);
        let t_str = google.tabs[i].title();
        let tlen = if t_str.len() > 13 { 13 } else { t_str.len() };
        draw_text(disp, tx + 8, wy + 12, &t_str[..tlen], if active { 0x00FFFFFF } else { 0x00CBD5E1 });
        draw_text(disp, tx + 118, wy + 12, "x", 0x0094A3B8);
    }
    if google.tab_count < CHROME_MAX_TABS {
        let new_x = wx + 10 + google.tab_count as u32 * 136;
        disp.round_card(new_x, wy + 6, 26, 26, 0x00334155, 0x0064748B);
        draw_text(disp, new_x + 9, wy + 11, "+", 0x00FFFFFF);
    }

    // 2. Navigation Toolbar & Editable URL Omnibox (wy + 34 .. wy + 70)
    disp.fill(wx + 2, wy + 34, ww - 4, 36, 0x001E293B);
    disp.round_card(wx + 12, wy + 38, 26, 26, 0x000F172A, 0x00475569);
    draw_text(disp, wx + 21, wy + 44, "<", if tab.history_pos > 0 { 0x00FFFFFF } else { 0x0064748B });
    disp.round_card(wx + 42, wy + 38, 26, 26, 0x000F172A, 0x00475569);
    draw_text(disp, wx + 51, wy + 44, ">", if tab.history_pos + 1 < tab.history_count { 0x00FFFFFF } else { 0x0064748B });
    disp.round_card(wx + 72, wy + 38, 26, 26, 0x000F172A, 0x00475569);
    draw_text(disp, wx + 81, wy + 44, "R", 0x0034D399);
    disp.round_card(wx + 102, wy + 38, 26, 26, 0x000F172A, 0x00475569);
    draw_text(disp, wx + 111, wy + 44, "H", 0x0038BDF8);

    // Editable Address Bar (Omnibox)
    let url_border = if google.focus == ChromeFocus::UrlBar { 0x00FACC15 } else { 0x003B82F6 };
    let url_w = ww - 300;
    disp.round_card(wx + 134, wy + 38, url_w, 26, 0x000F172A, url_border);
    if !state.wifi_connected {
        draw_text(disp, wx + 144, wy + 44, "chrome://dino (Offline)", 0x00F87171);
    } else {
        let max_c = ((url_w - 20) / 8) as usize;
        let show_len = if tab.url_len > max_c { max_c } else { tab.url_len };
        if google.focus == ChromeFocus::UrlBar && google.url_select_all && show_len > 0 {
            disp.fill(wx + 142, wy + 42, show_len as u32 * 8 + 4, 18, 0x001D4ED8);
        }
        if let Ok(u) = core::str::from_utf8(&tab.url_buf[..show_len]) {
            draw_text(disp, wx + 144, wy + 44, u, if google.focus == ChromeFocus::UrlBar { 0x00FFFFFF } else { 0x0034D399 });
        }
        if google.focus == ChromeFocus::UrlBar {
            let ux = wx + 144 + show_len as u32 * 8;
            if ux < wx + 134 + url_w - 6 {
                disp.fill(ux, wy + 42, 2, 16, 0x00FACC15);
            }
        }
    }

    // Bookmark Star [*]
    disp.round_card(wx + ww - 162, wy + 38, 26, 26, 0x000F172A, 0x00475569);
    draw_text(disp, wx + ww - 153, wy + 44, "*", if google.bookmarked_flash { 0x00FACC15 } else { 0x0094A3B8 });

    // Online / Profile Pill
    if state.wifi_connected {
        disp.round_card(wx + ww - 130, wy + 38, 116, 26, 0x00134E4A, 0x002DD4BF);
        draw_text(disp, wx + ww - 122, wy + 44, "* ONLINE [YV]", 0x0034D399);
    } else {
        disp.round_card(wx + ww - 130, wy + 38, 116, 26, 0x00450A0A, 0x00EF4444);
        draw_text(disp, wx + ww - 122, wy + 44, "! OFFLINE", 0x00FCA5A5);
    }

    // 3. Chrome Bookmarks Bar (wy + 70 .. wy + 98)
    disp.fill(wx + 2, wy + 70, ww - 4, 28, 0x000F172A);
    disp.fill(wx + 2, wy + 97, ww - 4, 1, 0x00334155);
    let bm_labels = ["Google", "Gmail", "YouTube", "GitHub", "Images", "Maps", "History"];
    let bm_cols = [0x004285F4, 0x00EA4335, 0x00EF4444, 0x0038BDF8, 0x00FBBC05, 0x0034A853, 0x00A78BFA];
    for b in 0..7u32 {
        let bx = wx + 12 + b * 88;
        disp.round_card(bx, wy + 73, 82, 21, 0x001E293B, 0x00334155);
        disp.fill(bx + 5, wy + 79, 5, 9, bm_cols[b as usize]);
        draw_text(disp, bx + 14, wy + 76, bm_labels[b as usize], 0x00E2E8F0);
    }

    // 4. Main Viewport (Light Browser Canvas)
    disp.fill(wx + 6, wy + 98, ww - 12, wh - 122, 0x00F8FAFC);

    if !state.wifi_connected {
        let cx = wx + (ww - 460) / 2;
        disp.round_card(cx, wy + 124, 460, 275, 0x00FFFFFF, 0x00CBD5E1);
        disp.fill(cx + 206, wy + 142, 48, 40, 0x00334155);
        disp.fill(cx + 228, wy + 148, 6, 6, 0x00FFFFFF);
        draw_text_large(disp, cx + 138, wy + 194, "No internet", 0x000F172A);
        draw_text(disp, cx + 44, wy + 236, "Your Wi-Fi radio is disconnected in Micro-OS.", 0x00475569);
        disp.round_card(cx + 120, wy + 290, 220, 38, 0x001A73E8, 0x001557B0);
        draw_text(disp, cx + 162, wy + 302, "Connect Wi-Fi Now", 0x00FFFFFF);
        disp.round_card(cx + 120, wy + 338, 220, 36, 0x00E2E8F0, 0x0094A3B8);
        draw_text(disp, cx + 154, wy + 349, "Open Wi-Fi Center", 0x000F172A);
    } else {
        match tab.page {
            GooglePage::Home => {
                draw_text(disp, wx + ww - 178, wy + 112, "Gmail", 0x001E293B);
                draw_text(disp, wx + ww - 118, wy + 112, "Images", 0x001E293B);
                disp.round_card(wx + ww - 54, wy + 107, 36, 24, 0x001A73E8, 0x001557B0);
                draw_text(disp, wx + ww - 44, wy + 112, "YV", 0x00FFFFFF);

                draw_google_wordmark(disp, wx + (ww - 96) / 2, wy + 144, true);

                let sx = wx + (ww - 468) / 2;
                let s_bd = if google.focus == ChromeFocus::SearchBox { 0x001A73E8 } else { 0x0094A3B8 };
                disp.round_card(sx, wy + 194, 468, 38, 0x00FFFFFF, s_bd);
                draw_text(disp, sx + 14, wy + 206, "Q", 0x004285F4);
                if tab.query_len > 0 {
                    if let Ok(q) = core::str::from_utf8(&tab.query_buf[..tab.query_len]) {
                        draw_text(disp, sx + 36, wy + 206, q, 0x000F172A);
                    }
                    draw_text(disp, sx + 444, wy + 206, "X", 0x0064748B);
                } else {
                    draw_text(disp, sx + 36, wy + 206, "Search Google, or click top URL bar...", 0x0094A3B8);
                }
                if google.focus == ChromeFocus::SearchBox {
                    let cx = sx + 36 + (tab.query_len as u32 * 8);
                    if cx < sx + 432 {
                        disp.fill(cx, wy + 204, 2, 18, 0x001A73E8);
                    }
                }

                let mid = wx + ww / 2;
                disp.round_card(mid - 156, wy + 244, 146, 32, 0x00E2E8F0, 0x00CBD5E1);
                draw_text(disp, mid - 135, wy + 253, "Google Search", 0x001E293B);
                disp.round_card(mid + 8, wy + 244, 160, 32, 0x00E2E8F0, 0x00CBD5E1);
                draw_text(disp, mid + 20, wy + 253, "I'm Feeling Lucky", 0x001E293B);

                let gx = wx + (ww - 612) / 2;
                draw_text(disp, gx, wy + 286, "Quick Shortcuts (Click any tile or type above + [Enter]):", 0x00475569);
                let dials: [[(&str, &str, u32); 4]; 2] = [
                    [
                        ("JAIN Univ", "FET Campus", 0x004285F4),
                        ("Gmail Inbox", "4 Unread", 0x00EA4335),
                        ("YouTube", "OS Videos", 0x00DC2626),
                        ("GitHub", "Micro-OS", 0x000F172A),
                    ],
                    [
                        ("Weather", "Bengaluru", 0x00F59E0B),
                        ("Google Maps", "Campus Map", 0x0034A853),
                        ("Micro-OS", "Rust Kernel", 0x007C3AED),
                        ("Vyshnavi", "25BTRCL294", 0x000284C7),
                    ],
                ];
                for r in 0..2u32 {
                    let by = wy + 306 + r * 60;
                    for c in 0..4u32 {
                        let bx = gx + c * 156;
                        let (t, sub, acc) = dials[r as usize][c as usize];
                        disp.round_card(bx, by, 144, 48, 0x00FFFFFF, 0x00CBD5E1);
                        disp.fill(bx, by, 5, 48, acc);
                        draw_text(disp, bx + 12, by + 8, t, 0x000F172A);
                        draw_text(disp, bx + 12, by + 26, sub, 0x0064748B);
                    }
                }
            }
            GooglePage::Results => {
                draw_google_wordmark(disp, wx + 20, wy + 116, false);
                let bar_w = ww - 186;
                let bd = if google.focus == ChromeFocus::SearchBox { 0x001A73E8 } else { 0x0094A3B8 };
                disp.round_card(wx + 82, wy + 108, bar_w, 30, 0x00FFFFFF, bd);
                let max_q = ((bar_w - 36) / 8) as usize;
                let qlen = if tab.query_len > max_q { max_q } else { tab.query_len };
                if qlen > 0 {
                    if let Ok(q) = core::str::from_utf8(&tab.query_buf[..qlen]) {
                        draw_text(disp, wx + 92, wy + 116, q, 0x000F172A);
                    }
                    draw_text(disp, wx + ww - 126, wy + 116, "X", 0x0064748B);
                } else {
                    draw_text(disp, wx + 92, wy + 116, "Type search query...", 0x0094A3B8);
                }
                if google.focus == ChromeFocus::SearchBox {
                    let cx = wx + 92 + qlen as u32 * 8;
                    if cx < wx + ww - 134 {
                        disp.fill(cx, wy + 114, 2, 16, 0x001A73E8);
                    }
                }
                disp.round_card(wx + ww - 98, wy + 108, 78, 30, 0x001A73E8, 0x001557B0);
                draw_text(disp, wx + ww - 84, wy + 116, "Search", 0x00FFFFFF);

                let tab_names = ["All", "Images", "News", "Academic"];
                let tab_x = [wx + 24, wx + 92, wx + 180, wx + 258];
                let tab_w = [60, 80, 70, 100];
                for t in 0..4usize {
                    let active = tab.filter_tab == t as u8;
                    disp.round_card(tab_x[t], wy + 144, tab_w[t], 22, if active { 0x00E0F2FE } else { 0x00F1F5F9 }, 0x00CBD5E1);
                    draw_text(disp, tab_x[t] + 10, wy + 148, tab_names[t], if active { 0x001A73E8 } else { 0x00475569 });
                    if active {
                        disp.fill(tab_x[t], wy + 164, tab_w[t], 2, 0x001A73E8);
                    }
                }
                draw_text(disp, wx + 372, wy + 149, "About 1,420,000 results (0.04s)", 0x0064748B);

                let active_q = &tab.active_query_buf[..tab.active_query_len];
                let cat = classify_google_query(active_q);
                let entries = get_google_entries(cat);

                if tab.filter_tab == 1 {
                    let img_cols = [0x003B82F6, 0x0010B981, 0x00F59E0B, 0x008B5CF6, 0x00EF4444, 0x000D9488];
                    let img_tags = ["Diagram", "Kernel", "Telemetry", "Campus", "Browser", "Docs"];
                    let card_w = (ww - 72) / 3;
                    for r in 0..2usize {
                        let iy = wy + 178 + r as u32 * 128;
                        for c in 0..3usize {
                            let idx = r * 3 + c;
                            let ix = wx + 24 + c as u32 * (card_w + 12);
                            disp.round_card(ix, iy, card_w, 114, 0x00FFFFFF, 0x00CBD5E1);
                            disp.fill(ix + 8, iy + 8, card_w - 16, 68, img_cols[idx]);
                            draw_text(disp, ix + 18, iy + 34, img_tags[idx], 0x00FFFFFF);
                            let max_t = ((card_w - 16) / 8) as usize;
                            let tlen = if entries[c].title.len() > max_t { max_t } else { entries[c].title.len() };
                            draw_text(disp, ix + 8, iy + 86, &entries[c].title[..tlen], 0x000F172A);
                        }
                    }
                } else {
                    disp.round_card(wx + 24, wy + 176, ww - 48, 56, 0x00EFF6FF, 0x0060A5FA);
                    match cat {
                        7 => {
                            let ans = eval_google_math(active_q).unwrap_or(0);
                            draw_text(disp, wx + 36, wy + 184, "Google Instant Calculator Result:", 0x001D4ED8);
                            let mut num_buf = [0u8; 24];
                            let nlen = format_i64(ans, &mut num_buf);
                            if let Ok(s) = core::str::from_utf8(&num_buf[..nlen]) {
                                draw_text_large(disp, wx + 36, wy + 198, s, 0x000F172A);
                            }
                        }
                        1 => {
                            draw_text(disp, wx + 36, wy + 184, "Weather | Bengaluru South (JAIN FET) - LIVE", 0x00B45309);
                            draw_text(disp, wx + 36, wy + 204, "24 C Partly Cloudy | Humidity: 62% | Wind: 11 km/h NE | AQI 42", 0x000F172A);
                        }
                        2 => {
                            draw_text(disp, wx + 36, wy + 184, "Verified Student Card: Yeddula Vyshnavi (USN: 25BTRCL294)", 0x00047857);
                            draw_text(disp, wx + 36, wy + 204, "B.Tech CSE Sec E | JAIN FET | Course: 25PCCS201 Operating Systems", 0x000F172A);
                        }
                        3 => {
                            draw_text(disp, wx + 36, wy + 184, "Institution Panel: JAIN (Deemed-to-be University), FET Campus", 0x001D4ED8);
                            draw_text(disp, wx + 36, wy + 204, "Global Campus Bengaluru | Wi-Fi: Jain_Student | OS Lab Active", 0x000F172A);
                        }
                        4 => {
                            draw_text(disp, wx + 36, wy + 184, "Micro-OS Kernel Info: 64-bit Bare-Metal Rust UEFI Workstation", 0x006D28D9);
                            draw_text(disp, wx + 36, wy + 204, "Linear 32bpp GOP Graphics + Dirty-Rect Cursor + SJF Scheduler", 0x000F172A);
                        }
                        _ => {
                            draw_text(disp, wx + 36, wy + 184, "Google Web Search Results (Click any result below to open):", 0x001D4ED8);
                            draw_text(disp, wx + 36, wy + 204, "Query:", 0x00475569);
                            if let Ok(q) = core::str::from_utf8(&tab.active_query_buf[..tab.active_query_len]) {
                                draw_text(disp, wx + 92, wy + 204, q, 0x000F172A);
                            }
                        }
                    }

                    for idx in 0..3usize {
                        let cy = wy + 242 + idx as u32 * 66;
                        let e = entries[idx];
                        disp.round_card(wx + 24, cy, ww - 48, 60, 0x00FFFFFF, 0x00CBD5E1);
                        draw_text(disp, wx + 34, cy + 5, e.url, 0x00047857);
                        draw_text(disp, wx + 34, cy + 21, e.title, 0x001A0DAB);
                        let snip = if tab.filter_tab == 2 { e.snippet2 } else { e.snippet1 };
                        draw_text(disp, wx + 34, cy + 39, snip, 0x00475569);
                    }
                }
            }
            GooglePage::Reader(idx) => {
                let active_q = &tab.active_query_buf[..tab.active_query_len];
                let cat = classify_google_query(active_q);
                let entries = get_google_entries(cat);
                let e = entries[(idx as usize) % 3];

                disp.round_card(wx + 22, wy + 110, 188, 26, 0x001A73E8, 0x001557B0);
                draw_text(disp, wx + 36, wy + 116, "< Back to Results", 0x00FFFFFF);
                disp.round_card(wx + 224, wy + 110, 140, 26, 0x00E2E8F0, 0x0094A3B8);
                draw_text(disp, wx + 246, wy + 116, "Google Home", 0x000F172A);

                let box_h = if wy + wh - 28 > wy + 146 { wy + wh - 28 - (wy + 146) } else { 270 };
                disp.round_card(wx + 22, wy + 146, ww - 44, box_h, 0x00FFFFFF, 0x00CBD5E1);
                disp.fill(wx + 22, wy + 146, ww - 44, 52, 0x000F172A);
                draw_text(disp, wx + 36, wy + 156, e.title, 0x0038BDF8);
                draw_text(disp, wx + 36, wy + 174, e.url, 0x0034D399);
                for line_idx in 0..7 {
                    draw_text(disp, wx + 36, wy + 212 + line_idx as u32 * 30, e.page_lines[line_idx], 0x001E293B);
                }
            }
            GooglePage::Gmail => render_chrome_gmail(disp, tab, wx, wy, ww, wh),
            GooglePage::YouTube => render_chrome_youtube(disp, tab, wx, wy, ww),
            GooglePage::GitHub => render_chrome_github(disp, tab, wx, wy, ww, wh),
            GooglePage::Maps => render_chrome_maps(disp, tab, wx, wy, ww, wh),
            GooglePage::History => render_chrome_history(disp, tab, wx, wy, ww),
        }
    }

    // Account Popup Overlay (when [YV] clicked)
    if google.account_popup {
        disp.round_card(wx + ww - 270, wy + 70, 254, 112, 0x000F172A, 0x0038BDF8);
        draw_text(disp, wx + ww - 256, wy + 82, "Chrome Account: Yeddula Vyshnavi", 0x00FFFFFF);
        draw_text(disp, wx + ww - 256, wy + 102, "USN: 25BTRCL294 | Sec E | JAIN", 0x0034D399);
        draw_text(disp, wx + ww - 256, wy + 122, "Sync: Local UEFI Session Active", 0x0038BDF8);
        draw_text(disp, wx + ww - 256, wy + 142, "Tabs: Multi-Tab | Mode: Offline", 0x00FACC15);
        draw_text(disp, wx + ww - 256, wy + 160, "[Tab] toggles URL/Search Focus", 0x0094A3B8);
    }

    // Footer Status Strip inside Google Chrome
    disp.fill(wx + 6, wy + wh - 24, ww - 12, 20, 0x000F172A);
    draw_text(disp, wx + 16, wy + wh - 20, "Google Chrome | [Tab] Switch URL/Search | Click [+], Bookmarks, Gmail, YouTube | [Esc] Close", 0x0094A3B8);
}

fn render_os(disp: &Display, state: &OsState, term: &TerminalEngine, calc: &CalculatorState, google: &GoogleBrowserState) {
    let base_color = if state.theme_mode == 0 { 0x000A192F } else { 0x00050814 };
    for y in 0..disp.height {
        let shade = (y * 28 / disp.height) as u32;
        let color = base_color + (shade << 8) + shade * 2;
        for x in 0..disp.width {
            disp.pixel(x, y, color);
        }
    }

    // Top Helper Banner with ALL SHORTCUTS!
    disp.fill(0, 0, disp.width, 24, 0x000F172A);
    disp.fill(0, 23, disp.width, 1, 0x00334155);
    if disp.width >= 1400 {
        draw_text(disp, 12, 8, "Shortcuts: [G] Google | [L] Laptop | [W] Wi-Fi | [C] Calc | [T] Terminal | [S] Settings | [R] Research | [Esc] Close", 0x0038BDF8);
    } else {
        draw_text(disp, 12, 8, "Keys: [G]Google [L]PC [W]WiFi [C]Calc [T]Term [S]Set [R]Res [Esc]Close", 0x0038BDF8);
    }
    draw_text(disp, disp.width - 450, 8, "Mouse/Touch: Active", 0x0034D399);
    draw_text(disp, disp.width - 240, 8, "Student: Yeddula Vyshnavi", 0x0034D399);

    // Left Icon Column
    draw_icon_terminal(disp, 26, 32);
    draw_icon_wifi(disp,     26, 107, state.wifi_connected);
    draw_icon_laptop(disp,   26, 182);
    draw_icon_calc(disp,     26, 257);
    draw_icon_settings(disp, 26, 332);
    draw_icon_research(disp, 26, 407);
    draw_icon_google(disp,   26, 482);

    // Windows
    if state.active_app != 0 {
        let (wx, wy, ww, wh) = app_window_rect(disp.width, disp.height, state.active_app);

        disp.fill(wx + 6, wy + 6, ww, wh, 0x00050810);
        disp.fill(wx, wy, ww, wh, 0x000F172A);

        disp.fill(wx, wy, ww, 34, 0x001E293B);
        disp.fill(wx, wy + 33, ww, 1, 0x00334155);

        // Window Close Button [X]
        disp.fill(wx + ww - 65, wy + 10, 14, 14, 0x00334155);
        disp.fill(wx + ww - 45, wy + 10, 14, 14, 0x00334155);
        disp.fill(wx + ww - 26, wy + 7, 20, 20, 0x00EF4444);
        draw_text(disp, wx + ww - 21, wy + 11, "X", 0x00FFFFFF);

        // ==========================================
        // APP 3: REAL WORKING INTERACTIVE CALCULATOR
        // ==========================================
        if state.active_app == '3' as u16 {
            draw_text(disp, wx + 16, wy + 13, "Calculator - Standard Scientific (Type numbers or click)", 0x0060A5FA);
            disp.fill(wx + 18, wy + 48, ww - 36, wh - 62, 0x001E293B);

            // Digital LCD Display Screen
            disp.round_card(wx + 35, wy + 58, 570, 60, 0x000F172A, 0x0038BDF8);

            // History expression above
            if calc.op != 0 {
                let mut exp_buf = [0u8; 24];
                let exp_len = format_i64(calc.stored_val, &mut exp_buf);
                if let Ok(s) = core::str::from_utf8(&exp_buf[..exp_len]) {
                    draw_text(disp, wx + 50, wy + 66, s, 0x0094A3B8);
                    let op_char = [calc.op];
                    if let Ok(op_s) = core::str::from_utf8(&op_char) {
                        draw_text(disp, wx + 50 + (exp_len as u32 * 6) + 4, wy + 66, op_s, 0x00FCD34D);
                    }
                }
            } else if calc.has_result {
                draw_text(disp, wx + 50, wy + 66, "Ans =", 0x0034D399);
            }

            // Main Large Digits Display
            if calc.is_error {
                draw_text(disp, wx + 50, wy + 84, "Error: Cannot divide by zero!", 0x00EF4444);
            } else {
                let mut num_buf = [0u8; 24];
                let num_len = format_i64(calc.display_val, &mut num_buf);
                if let Ok(s) = core::str::from_utf8(&num_buf[..num_len]) {
                    let rx = wx + 580 - (num_len as u32 * 13);
                    draw_text_large(disp, rx, wy + 82, s, 0x00FFFFFF);
                }
            }

            // Realistic Keypad Grid (4 Rows x 4 Cols)
            let btn_labels: [[&str; 4]; 4] = [
                ["7", "8", "9", "/"],
                ["4", "5", "6", "*"],
                ["1", "2", "3", "-"],
                ["0", "C", "=", "+"],
            ];

            for r in 0..4 {
                for c in 0..4 {
                    let bx = wx + 45 + c * 135;
                    let by = wy + 130 + r * 62;
                    let col = if c == 3 {
                        0x00D97706 // Amber for operators
                    } else if r == 3 && c == 2 {
                        0x00059669 // Emerald for Equals
                    } else if r == 3 && c == 1 {
                        0x00DC2626 // Red for Clear [C]
                    } else {
                        0x00334155 // Dark Slate for digits
                    };
                    disp.round_card(bx as u32, by as u32, 120, 52, col, 0x0064748B);
                    draw_text_large(disp, bx as u32 + 54, by as u32 + 18, btn_labels[r as usize][c as usize], 0x00FFFFFF);
                }
            }

            disp.fill(wx + 18, wy + wh - 36, ww - 36, 22, 0x000F172A);
            draw_text(disp, wx + 30, wy + wh - 28, "Keyboard: Type numbers, +, -, *, /, = (Enter), Backspace, C to Clear | Esc to close", 0x0094A3B8);
        }

        // ==========================================
        // APP 4: TERMINAL (vysh-sh)
        // ==========================================
        else if state.active_app == '4' as u16 {
            draw_text(disp, wx + 16, wy + 13, "Terminal Shell - vysh-sh (Type 'exit' or press [Esc] to close)", 0x0022C55E);
            disp.fill(wx + 18, wy + 48, ww - 36, wh - 62, 0x00000000);

            for i in 0..term.count {
                let ty_pos = wy + 58 + (i as u32 * 20);
                if let Ok(s) = core::str::from_utf8(&term.lines[i]) {
                    draw_text(disp, wx + 28, ty_pos, s, term.colors[i]);
                }
            }

            let prompt_y = wy + 58 + (term.count as u32 * 20);
            if prompt_y < wy + wh - 40 {
                draw_text(disp, wx + 28, prompt_y, "vysh-sh> ", 0x0034D399);

                if let Ok(s) = core::str::from_utf8(&term.input_buf[..term.input_len]) {
                    draw_text(disp, wx + 100, prompt_y, s, 0x00FFFFFF);
                }

                let cursor_x = wx + 100 + (term.input_len as u32 * 8);
                disp.fill(cursor_x, prompt_y, 8, 16, 0x0022C55E);
            }

            disp.fill(wx + 18, wy + wh - 38, ww - 36, 24, 0x0018181B);
            disp.fill(wx + 18, wy + wh - 38, ww - 36, 1, 0x00334155);
            draw_text(disp, wx + 28, wy + wh - 30, "Commands: wifi scan | wifi connect | ping 8.8.8.8 | help | exit [Press Esc to close]", 0x0094A3B8);
        }

        // ==========================================
        // APP 2: WI-FI CENTER
        // ==========================================
        else if state.active_app == '2' as u16 {
            draw_text(disp, wx + 16, wy + 13, "Wi-Fi & Hotspot Center (Press [Esc] to close)", 0x00FFFFFF);
            disp.fill(wx + 18, wy + 48, ww - 36, wh - 62, 0x001E293B);

            if state.wifi_connected {
                disp.round_card(wx + 32, wy + 60, 538, 38, 0x00134E4A, 0x002DD4BF);
                let conn_banner = match state.wifi_hotspot_id {
                    2 => "STATUS: CONNECTED TO 'VYSHUUU' (PERSONAL HOTSPOT)",
                    3 => "STATUS: CONNECTED TO 'FET - STUDENTS' (CAMPUS WI-FI)",
                    4 => "STATUS: CONNECTED TO 'SAMMI'S IPHONE' (HOTSPOT)",
                    _ => "STATUS: CONNECTED TO 'JAIN_STUDENT' (CAMPUS WI-FI 6)",
                };
                draw_text(disp, wx + 44, wy + 72, conn_banner, 0x002DD4BF);
            } else {
                disp.round_card(wx + 32, wy + 60, 538, 38, 0x00450A0A, 0x00F87171);
                draw_text(disp, wx + 44, wy + 72, "STATUS: WI-FI DISCONNECTED - CLICK OR PRESS 1-4 TO CONNECT", 0x00FCA5A5);
            }

            draw_text(disp, wx + 32, wy + 108, "Your Laptop Saved Networks & Hotspots (Press 1-4 to connect):", 0x0038BDF8);

            // 1. Jain_Student
            let b1 = if state.wifi_connected && state.wifi_hotspot_id == 1 { 0x0010B981 } else { 0x00334155 };
            disp.round_card(wx + 32, wy + 128, 538, 38, 0x000F172A, b1);
            draw_text(disp, wx + 44, wy + 136, "[1] Jain_Student (JAIN University Campus Network)", 0x00FFFFFF);
            draw_text(disp, wx + 44, wy + 150, "Signal: 99% [||||] | Security: 802.1X Enterprise | Band: 5GHz", 0x0094A3B8);
            if state.wifi_connected && state.wifi_hotspot_id == 1 {
                draw_text(disp, wx + 450, wy + 142, "* CONNECTED *", 0x0034D399);
            }

            // 2. Vyshuuu (sony5117)
            let b2 = if state.wifi_connected && state.wifi_hotspot_id == 2 { 0x0010B981 } else { 0x00334155 };
            disp.round_card(wx + 32, wy + 172, 538, 38, 0x000F172A, b2);
            draw_text(disp, wx + 44, wy + 180, "[2] Vyshuuu (Personal Hotspot - Password: sony5117)", 0x00FFFFFF);
            draw_text(disp, wx + 44, wy + 194, "Signal: 98% [||||] | Security: WPA3-Personal | Band: 5GHz", 0x0094A3B8);
            if state.wifi_connected && state.wifi_hotspot_id == 2 {
                draw_text(disp, wx + 450, wy + 186, "* CONNECTED *", 0x0034D399);
            }

            // 3. FET - Students
            let b3 = if state.wifi_connected && state.wifi_hotspot_id == 3 { 0x0010B981 } else { 0x00334155 };
            disp.round_card(wx + 32, wy + 216, 538, 38, 0x000F172A, b3);
            draw_text(disp, wx + 44, wy + 224, "[3] FET - Students (JAIN FET Campus Network)", 0x00FFFFFF);
            draw_text(disp, wx + 44, wy + 238, "Signal: 95% [||||] | Security: 802.1X Enterprise | VLAN: 104", 0x0094A3B8);
            if state.wifi_connected && state.wifi_hotspot_id == 3 {
                draw_text(disp, wx + 450, wy + 230, "* CONNECTED *", 0x0034D399);
            }

            // 4. Sammi's iPhone (Sammi@123)
            let b4 = if state.wifi_connected && state.wifi_hotspot_id == 4 { 0x0010B981 } else { 0x00334155 };
            disp.round_card(wx + 32, wy + 260, 538, 38, 0x000F172A, b4);
            draw_text(disp, wx + 44, wy + 268, "[4] Sammi's iPhone (Hotspot - Password: Sammi@123)", 0x00FFFFFF);
            draw_text(disp, wx + 44, wy + 282, "Signal: 90% [|||.] | Security: WPA2-PSK | Band: 2.4GHz", 0x0094A3B8);
            if state.wifi_connected && state.wifi_hotspot_id == 4 {
                draw_text(disp, wx + 450, wy + 274, "* CONNECTED *", 0x0034D399);
            }

            // Bottom Diagnostics Card
            disp.round_card(wx + 32, wy + 306, 538, 92, 0x000F172A, 0x000D9488);
            if state.wifi_connected {
                let ip_str = if state.wifi_hotspot_id == 2 {
                    "IPv4: 192.168.43.105 | Mask: 255.255.255.0 | Gateway: 192.168.43.1"
                } else if state.wifi_hotspot_id == 4 {
                    "IPv4: 172.20.10.2    | Mask: 255.255.255.240 | Gateway: 172.20.10.1"
                } else {
                    "IPv4: 172.20.253.58  | Mask: 255.255.192.0 | Gateway: 172.20.192.1"
                };
                draw_text(disp, wx + 44, wy + 318, ip_str, 0x002DD4BF);
                draw_text(disp, wx + 44, wy + 338, "Hardware Adapter: Intel(R) Wi-Fi 6 AX203 (B8:F7:75:A5:34:0D)", 0x00FFFFFF);
                draw_text(disp, wx + 44, wy + 358, "DNS: 172.20.192.1, 8.8.8.8 | Link Speed: 1.2 Gbps (Wi-Fi 6)", 0x0094A3B8);
                draw_text(disp, wx + 44, wy + 378, "Press 1-4 to switch network | Press [5] to disconnect | [Esc] close", 0x00FCD34D);
            } else {
                draw_text(disp, wx + 44, wy + 338, "Adapter: Intel(R) Wi-Fi 6 AX203 | Status: Radio Enabled, Disconnected", 0x00F87171);
                draw_text(disp, wx + 44, wy + 360, "Click any network above or press 1-4 to connect instantly", 0x00FFFFFF);
            }
        }

        // ==========================================
        // APP 1: LAPTOP / THIS PC
        // ==========================================
        else if state.active_app == '1' as u16 {
            draw_text(disp, wx + 16, wy + 13, "This PC - Hardware Information (Press [Esc] to close)", 0x00FFFFFF);
            disp.fill(wx + 18, wy + 48, ww - 36, wh - 62, 0x001E293B);

            draw_text(disp, wx + 35, wy + 64, "Storage Drives (Virtual SATA Controller):", 0x0038BDF8);
            
            disp.round_card(wx + 35, wy + 88, 255, 54, 0x000F172A, 0x00334155);
            disp.fill(wx + 45, wy + 98, 30, 30, 0x000284C7);
            draw_text(disp, wx + 84, wy + 96, "Local Disk (C:) - UEFI FAT", 0x00FFFFFF);
            disp.fill(wx + 84, wy + 114, 180, 6, 0x00334155);
            disp.fill(wx + 84, wy + 114, 45, 6, 0x000284C7);
            draw_text(disp, wx + 84, wy + 125, "32 MB total (Kernel Active)", 0x0094A3B8);

            disp.round_card(wx + 310, wy + 88, 255, 54, 0x000F172A, 0x00334155);
            disp.fill(wx + 320, wy + 98, 30, 30, 0x0010B981);
            draw_text(disp, wx + 358, wy + 96, "Data Disk (D:) - Ext4", 0x00FFFFFF);
            disp.fill(wx + 358, wy + 114, 180, 6, 0x00334155);
            disp.fill(wx + 358, wy + 114, 110, 6, 0x0010B981);
            draw_text(disp, wx + 358, wy + 125, "256 GB total (18 GB used)", 0x0094A3B8);

            draw_text(disp, wx + 35, wy + 158, "System Files & Device Drivers:", 0x0038BDF8);
            draw_text(disp, wx + 35, wy + 180, "-> C:\\EFI\\BOOT\\BOOTX64.EFI        (47,104 bytes) [UEFI Kernel]", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 202, "-> C:\\OS\\Drivers\\wifi_80211.sys     (48,120 bytes) [Hotspot Radio]", 0x0034D399);
            draw_text(disp, wx + 35, wy + 224, "-> C:\\OS\\Drivers\\e1000_nic.sys      (32,768 bytes) [Gigabit LAN]", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 246, "-> C:\\Users\\vyshn\\Research.pdf     (1,248,500 B)  [Scheduler]", 0x00A78BFA);

            draw_text(disp, wx + 35, wy + 280, "Motherboard & Hardware Specifications:", 0x0038BDF8);
            draw_text(disp, wx + 35, wy + 304, "Processor    : x86_64 Long Mode Dual-Core Virtual CPU @ 2.80GHz", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 326, "Total RAM    : 16.0 GB DDR4 High-Speed RAM (Direct Mapped)", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 348, "Graphics     : UEFI GOP Linear Framebuffer (1024x768x32bpp)", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 370, "OS Platform  : VyshOS Microkernel v4.5 [Safe Bare-Metal Rust]", 0x002DD4BF);
        }

        // ==========================================
        // APP 5: SETTINGS
        // ==========================================
        else if state.active_app == '5' as u16 {
            draw_text(disp, wx + 16, wy + 13, "Settings & Device Specifications (Press [Esc] to close)", 0x00FFFFFF);
            disp.fill(wx + 18, wy + 48, ww - 36, wh - 62, 0x001E293B);

            draw_text(disp, wx + 35, wy + 65, "Device & Student Credentials:", 0x0038BDF8);
            draw_text(disp, wx + 35, wy + 90, "Device Name : VYSHNAVI-LAPTOP-X86", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 115, "Owner       : Yeddula Vyshnavi", 0x0034D399);
            draw_text(disp, wx + 35, wy + 140, "USN         : 25BTRCL294 (Section E)", 0x0034D399);
            draw_text(disp, wx + 35, wy + 165, "Institution : JAIN (Deemed-to-be University), FET Campus", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 190, "Course      : 25PCCS201 - Operating Systems", 0x0038BDF8);

            draw_text(disp, wx + 35, wy + 225, "Network Adapter & Wi-Fi Stack:", 0x0038BDF8);
            draw_text(disp, wx + 35, wy + 250, "Hardware Adapter : Intel 82540EM / VirtualBox NAT Wireless", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 275, "MAC Address      : 08:00:27:B4:9C:2A", 0x00FFFFFF);
            draw_text(disp, wx + 35, wy + 300, "Active Hotspot   : Vyshnavi_iPhone_5G (Signal 98%)", 0x002DD4BF);
            draw_text(disp, wx + 35, wy + 325, "Assigned IPv4    : 192.168.43.105 (Default GW 192.168.43.1)", 0x0034D399);
        }

        // ==========================================
        // APP 6: RESEARCH SCHEDULER
        // ==========================================
        else if state.active_app == '6' as u16 {
            draw_text(disp, wx + 16, wy + 13, "OS Research Activity - Workload-Aware Scheduler", 0x00FFFFFF);
            disp.fill(wx + 18, wy + 48, ww - 36, wh - 62, 0x001E293B);

            draw_text(disp, wx + 35, wy + 62, "Student: Yeddula Vyshnavi | USN: 25BTRCL294 | Sec: E", 0x0038BDF8);
            disp.fill(wx + 35, wy + 76, ww - 70, 1, 0x00334155);

            draw_text(disp, wx + 35, wy + 88, "Workload Selection (PDF Algorithm Rules):", 0x0038BDF8);
            draw_text(disp, wx + 35, wy + 108, "1. Uniform  2. Interactive  3. Bimodal  4. Heavy-Tail  5. Batch", 0x00FFFFFF);

            disp.round_card(wx + 35, wy + 130, 530, 42, 0x000F172A, 0x000284C7);
            draw_text(disp, wx + 48, wy + 142, "SELECTOR DECISION -> Shortest Job First (SJF)", 0x0038BDF8);
            draw_text(disp, wx + 48, wy + 156, "Rule 2 Activated: Batch (CV < 1.5) -> SJF Minimizes AWT", 0x0034D399);

            let policies = ["FCFS", "SJF", "SRTF", "RR-10", "Workload-Aware"];
            let colors = [0x00EF4444, 0x003B82F6, 0x0010B981, 0x00F59E0B, 0x0038BDF8];
            let widths = [130, 60, 50, 110, 48];

            for p in 0..5 {
                let py = wy + 210 + p as u32 * 26;
                draw_text(disp, wx + 35, py + 4, policies[p], 0x00FFFFFF);
                disp.fill(wx + 150, py, widths[p], 14, colors[p]);
                draw_text(disp, wx + 160 + widths[p], py + 4, "AWT Optimized", 0x0094A3B8);
            }
        }

        // ==========================================
        // APP 7: GOOGLE CHROME & SEARCH ENGINE
        // ==========================================
        else if state.active_app == '7' as u16 {
            render_google_app(disp, state, google, wx, wy, ww, wh);
        }
    }

    // Windows 11 Start Menu Popup (if open)
    if state.start_menu_open {
        let sx = 12;
        let sy = disp.height - 390;
        let sw = 330;
        let sh = 334;

        disp.fill(sx + 4, sy + 4, sw, sh, 0x00050810);
        disp.fill(sx, sy, sw, sh, 0x000F172A);
        disp.fill(sx, sy, sw, 1, 0x0038BDF8);

        disp.round_card(sx + 15, sy + 15, 300, 46, 0x001E293B, 0x00334155);
        disp.fill(sx + 25, sy + 23, 30, 30, 0x000284C7);
        draw_text(disp, sx + 32, sy + 32, "YV", 0x00FFFFFF);
        draw_text(disp, sx + 68, sy + 24, "Yeddula Vyshnavi", 0x00FFFFFF);
        draw_text(disp, sx + 68, sy + 38, "USN: 25BTRCL294 (Sec E)", 0x0034D399);

        draw_text(disp, sx + 18, sy + 74, "Quick Launch Shortcuts:", 0x0038BDF8);
        draw_text(disp, sx + 18, sy + 100, "[L] Laptop & Hardware Specs", 0x00FFFFFF);
        draw_text(disp, sx + 18, sy + 126, "[W] Wi-Fi & Hotspot Center", 0x002DD4BF);
        draw_text(disp, sx + 18, sy + 152, "[C] Interactive Calculator", 0x00FFFFFF);
        draw_text(disp, sx + 18, sy + 178, "[T] Terminal (vysh-sh)", 0x0022C55E);
        draw_text(disp, sx + 18, sy + 204, "[S] Settings & System Info", 0x00FFFFFF);
        draw_text(disp, sx + 18, sy + 230, "[R] Research Scheduler (PDF)", 0x00A78BFA);
        draw_text(disp, sx + 18, sy + 256, "[G] Google Chrome & Search", 0x00FACC15);

        disp.fill(sx, sy + 288, sw, 1, 0x00334155);
        draw_text(disp, sx + 18, sy + 304, "[*] Universal Close: Press [Esc] or [F4]", 0x0094A3B8);
    }

    // Taskbar (Bottom)
    let ty = disp.height - 48;
    disp.fill(0, ty, disp.width, 48, 0x000F172A);
    disp.fill(0, ty, disp.width, 1, 0x00334155);

    // [ ❖ Start ] Button
    let sb_border = if state.start_menu_open { 0x0038BDF8 } else { 0x000284C7 };
    disp.round_card(12, ty + 6, 88, 36, 0x000284C7, sb_border);
    disp.fill(20, ty + 14, 5, 5, 0x00EF4444);
    disp.fill(27, ty + 14, 5, 5, 0x0010B981);
    disp.fill(20, ty + 21, 5, 5, 0x003B82F6);
    disp.fill(27, ty + 21, 5, 5, 0x00F59E0B);
    draw_text(disp, 38, ty + 18, "Start", 0x00FFFFFF);

    // Search Box (Click opens Google!)
    disp.round_card(110, ty + 6, 205, 36, 0x001E293B, 0x00475569);
    draw_text(disp, 122, ty + 18, "Search Google [G]...", 0x0094A3B8);

    // Centered Pinned Icons on Taskbar
    let icons_x = if disp.width > 500 { (disp.width - 200) / 2 } else { 330 };
    disp.fill(icons_x,       ty + 14, 20, 20, 0x0018181B); // Terminal
    disp.fill(icons_x + 30,  ty + 14, 20, 20, 0x000D9488); // Wi-Fi
    disp.fill(icons_x + 60,  ty + 14, 20, 20, 0x000284C7); // Laptop
    disp.fill(icons_x + 90,  ty + 14, 20, 20, 0x002563EB); // Calc
    disp.fill(icons_x + 120, ty + 14, 20, 20, 0x00475569); // Settings
    disp.fill(icons_x + 150, ty + 14, 20, 20, 0x007C3AED); // Research
    // Google Chrome Icon
    disp.fill(icons_x + 180, ty + 14, 20, 20, 0x00F8FAFC);
    disp.fill(icons_x + 184, ty + 17, 12, 3,  0x00EA4335);
    disp.fill(icons_x + 183, ty + 20, 3,  8,  0x00FBBC05);
    disp.fill(icons_x + 184, ty + 28, 11, 3,  0x0034A853);
    disp.fill(icons_x + 190, ty + 23, 7,  5,  0x004285F4);

    if state.active_app == '4' as u16 {
        disp.fill(icons_x, ty + 38, 20, 2, 0x0022C55E);
    } else if state.active_app == '7' as u16 {
        disp.fill(icons_x + 180, ty + 38, 20, 2, 0x00FACC15);
    } else if state.active_app >= '1' as u16 && state.active_app <= '6' as u16 {
        let order = if state.active_app == '2' as u16 { 1 }
                    else if state.active_app == '1' as u16 { 2 }
                    else if state.active_app == '3' as u16 { 3 }
                    else if state.active_app == '5' as u16 { 4 }
                    else { 5 };
        disp.fill(icons_x + order * 30, ty + 38, 20, 2, 0x0038BDF8);
    }

    // System Tray
    if state.wifi_connected {
        let name = match state.wifi_hotspot_id {
            2 => "Wi-Fi: Vyshuuu",
            3 => "Wi-Fi: FET-Student",
            4 => "Wi-Fi: Sammi iPhone",
            _ => "Wi-Fi: Jain_Student",
        };
        disp.round_card(disp.width - 340, ty + 8, 150, 32, 0x00134E4A, 0x002DD4BF);
        draw_text(disp, disp.width - 334, ty + 18, name, 0x002DD4BF);
    } else {
        disp.round_card(disp.width - 340, ty + 8, 150, 32, 0x00334155, 0x0064748B);
        draw_text(disp, disp.width - 334, ty + 18, "Wi-Fi: Standby", 0x0094A3B8);
    }

    disp.fill(disp.width - 180, ty + 26, 3, 6, 0x00FFFFFF);
    disp.fill(disp.width - 175, ty + 22, 3, 10, 0x00FFFFFF);
    disp.fill(disp.width - 170, ty + 18, 3, 14, 0x00FFFFFF);

    disp.fill(disp.width - 150, ty + 20, 4, 10, 0x00FFFFFF);
    disp.fill(disp.width - 146, ty + 18, 6, 14, 0x00FFFFFF);

    disp.fill(disp.width - 130, ty + 19, 20, 12, 0x00FFFFFF);
    disp.fill(disp.width - 110, ty + 22, 2, 6, 0x00FFFFFF);
    disp.fill(disp.width - 128, ty + 21, 14, 8, 0x0010B981);

    // Live Hardware RTC Clock
    if state.time_len > 0 {
        if let Ok(ts) = core::str::from_utf8(&state.time_str[..state.time_len]) {
            draw_text(disp, disp.width - 96, ty + 15, ts, 0x00FFFFFF);
        }
    } else {
        draw_text(disp, disp.width - 96, ty + 15, "12:17 PM", 0x00FFFFFF);
    }

    if state.date_len > 0 {
        if let Ok(ds) = core::str::from_utf8(&state.date_str[..state.date_len]) {
            draw_text(disp, disp.width - 96, ty + 27, ds, 0x0094A3B8);
        }
    } else {
        draw_text(disp, disp.width - 96, ty + 27, "23/11/2026", 0x0094A3B8);
    }
}

fn update_time(rt: *mut RuntimeServices, state: &mut OsState) -> bool {
    if rt.is_null() {
        return false;
    }
    unsafe {
        let mut t = EfiTime::default();
        let status = ((*rt).get_time)(&mut t, 0);
        if status == 0 && t.year >= 2020 && t.year <= 2100 && t.month >= 1 && t.month <= 12 && t.day >= 1 && t.day <= 31 {
            if t.minute == state.last_minute && state.time_len > 0 {
                return false;
            }
            state.last_minute = t.minute;

            // 12-hour format
            let is_pm = t.hour >= 12;
            let h12 = if t.hour == 0 {
                12
            } else if t.hour > 12 {
                t.hour - 12
            } else {
                t.hour
            };

            let mut tb = [b' '; 12];
            let mut idx = 0;
            if h12 < 10 {
                tb[idx] = b'0' + h12 as u8;
                idx += 1;
            } else {
                tb[idx] = b'0' + (h12 / 10) as u8;
                idx += 1;
                tb[idx] = b'0' + (h12 % 10) as u8;
                idx += 1;
            }
            tb[idx] = b':';
            idx += 1;
            tb[idx] = b'0' + (t.minute / 10) as u8;
            idx += 1;
            tb[idx] = b'0' + (t.minute % 10) as u8;
            idx += 1;
            tb[idx] = b' ';
            idx += 1;
            if is_pm {
                tb[idx] = b'P';
                idx += 1;
                tb[idx] = b'M';
                idx += 1;
            } else {
                tb[idx] = b'A';
                idx += 1;
                tb[idx] = b'M';
                idx += 1;
            }
            state.time_str = tb;
            state.time_len = idx;

            // Format Date: DD/MM/YYYY (e.g. 23/11/2026)
            let mut db = [b' '; 12];
            let mut didx = 0;
            db[didx] = b'0' + (t.day / 10) as u8;
            didx += 1;
            db[didx] = b'0' + (t.day % 10) as u8;
            didx += 1;
            db[didx] = b'/';
            didx += 1;
            db[didx] = b'0' + (t.month / 10) as u8;
            didx += 1;
            db[didx] = b'0' + (t.month % 10) as u8;
            didx += 1;
            db[didx] = b'/';
            didx += 1;

            let yr = t.year;
            db[didx] = b'0' + ((yr / 1000) % 10) as u8;
            didx += 1;
            db[didx] = b'0' + ((yr / 100) % 10) as u8;
            didx += 1;
            db[didx] = b'0' + ((yr / 10) % 10) as u8;
            didx += 1;
            db[didx] = b'0' + (yr % 10) as u8;
            didx += 1;

            state.date_str = db;
            state.date_len = didx;

            return true;
        }

        // Fallback if hardware RTC not returned
        if state.time_len == 0 {
            let t_init = b"12:17 PM";
            state.time_str[..t_init.len()].copy_from_slice(t_init);
            state.time_len = t_init.len();

            let d_init = b"23/11/2026";
            state.date_str[..d_init.len()].copy_from_slice(d_init);
            state.date_len = d_init.len();
            return true;
        }

        false
    }
}

fn select_best_resolution(gop: *mut GraphicsOutputProtocol) {
    unsafe {
        if gop.is_null() || (*gop).mode.is_null() {
            return;
        }
        let mode_ptr = (*gop).mode;
        let max_modes = (*mode_ptr).max_mode;
        let mut best_mode = (*mode_ptr).mode;
        let mut best_pixels: u64 = 0;

        if !(*mode_ptr).info.is_null() {
            best_pixels = ((*(*mode_ptr).info).horizontal_resolution as u64)
                * ((*(*mode_ptr).info).vertical_resolution as u64);
        }

        for m in 0..max_modes {
            let mut info_size: usize = 0;
            let mut info_ptr: *mut GopModeInfo = core::ptr::null_mut();
            let status = ((*gop).query_mode)(gop, m, &mut info_size, &mut info_ptr);
            if status == 0 && !info_ptr.is_null() {
                let w = (*info_ptr).horizontal_resolution;
                let h = (*info_ptr).vertical_resolution;
                let px = (w as u64) * (h as u64);
                // Prefer 1920x1080 Full HD, or highest resolution available
                if (w == 1920 && h == 1080) || px > best_pixels {
                    best_pixels = px;
                    best_mode = m;
                    if w == 1920 && h == 1080 {
                        break;
                    }
                }
            }
        }

        if best_mode != (*mode_ptr).mode {
            let _ = ((*gop).set_mode)(gop, best_mode);
        }
    }
}

// ==========================================
// 8. MAIN KERNEL ENTRY POINT
// ==========================================

#[unsafe(no_mangle)]
pub extern "efiapi" fn efi_main(
    _image_handle: usize,
    system_table: *mut SystemTable,
) -> usize {
    unsafe {
        let boot_services = (*system_table).boot_services;
        let con_in = (*system_table).con_in;
        let rt = (*system_table).runtime_services;

        let mut gop: *mut GraphicsOutputProtocol = core::ptr::null_mut();
        let status = ((*boot_services).locate_protocol)(
            &GOP_GUID,
            0,
            &mut gop as *mut _ as *mut usize,
        );

        let mut abs_pointer: *mut EfiAbsolutePointerProtocol = core::ptr::null_mut();
        let _abs_status = ((*boot_services).locate_protocol)(
            &ABSOLUTE_POINTER_GUID,
            0,
            &mut abs_pointer as *mut _ as *mut usize,
        );

        let mut pointer: *mut EfiSimplePointerProtocol = core::ptr::null_mut();
        let _rel_status = ((*boot_services).locate_protocol)(
            &POINTER_GUID,
            0,
            &mut pointer as *mut _ as *mut usize,
        );

        if !abs_pointer.is_null() {
            let _ = ((*abs_pointer).reset)(abs_pointer, false);
        }
        if !pointer.is_null() {
            let _ = ((*pointer).reset)(pointer, false);
        }

        if status == 0 && !gop.is_null() {
            select_best_resolution(gop);

            let mode = (*gop).mode;
            let info = (*mode).info;

            let display = Display {
                fb: (*mode).frame_buffer_base as *mut u32,
                width: (*info).horizontal_resolution,
                height: (*info).vertical_resolution,
                stride: (*info).pixels_per_scan_line,
            };

            let mut state = OsState {
                screen_width: display.width,
                screen_height: display.height,
                active_app: 0,             // Clean Desktop on boot with shortcut banner!
                mouse_x: display.width / 2,
                mouse_y: display.height / 2,
                wifi_connected: true,      // Automatically connected to hotspot!
                wifi_hotspot_id: 1,        // Vyshnavi iPhone Hotspot!
                start_menu_open: false,
                theme_mode: 0,
                time_str: [b' '; 12],
                time_len: 0,
                date_str: [b' '; 12],
                date_len: 0,
                last_minute: 255,
            };

            let mut term = TerminalEngine::new();
            let mut calc = CalculatorState::new();
            let mut google = GoogleBrowserState::new();

            let mut hw_mouse = Ps2Mouse::new();
            hw_mouse.init();
            let mut was_mouse_pressed = false;

            update_time(rt, &mut state);
            render_os(&display, &state, &term, &calc, &google);

            let mut mouse_buf = MouseCursorBuffer::new();
            mouse_buf.draw(&display, state.mouse_x, state.mouse_y);

            let mut p_state = EfiSimplePointerState {
                relative_movement_x: 0,
                relative_movement_y: 0,
                relative_movement_z: 0,
                left_button: false,
                right_button: false,
            };
            let mut was_rel_pressed = false;

            let mut abs_state = EfiAbsolutePointerState {
                current_x: 0,
                current_y: 0,
                current_z: 0,
                active_buttons: 0,
            };
            let mut was_abs_pressed = false;

            let mut key = InputKey { scan_code: 0, unicode_char: 0 };
            let mut tick_counter: u32 = 0;

            loop {
                let mut screen_needs_render = false;
                let mut moved = false;

                tick_counter = tick_counter.wrapping_add(1);
                if tick_counter % 50_000 == 0 {
                    if update_time(rt, &mut state) {
                        screen_needs_render = true;
                    }
                }

                // 1. Check Hardware PS/2 Touchpad / Mouse (Direct 8042 Port 0x60/0x64)
                let mut mouse_dx = 0;
                let mut mouse_dy = 0;
                let mut mouse_clicked = false;
                let mut any_mouse = false;

                while let Some((dx, dy, left_click)) = hw_mouse.poll() {
                    mouse_dx += dx;
                    mouse_dy += dy;
                    if left_click {
                        mouse_clicked = true;
                    }
                    any_mouse = true;
                }

                if any_mouse {
                    if mouse_dx != 0 || mouse_dy != 0 {
                        let nx = state.mouse_x as i32 + (mouse_dx * 2);
                        state.mouse_x = if nx < 5 { 5 } else if nx > (display.width - 20) as i32 { display.width - 20 } else { nx as u32 };

                        let ny = state.mouse_y as i32 + (mouse_dy * 2);
                        state.mouse_y = if ny < 5 { 5 } else if ny > (display.height - 25) as i32 { display.height - 25 } else { ny as u32 };

                        moved = true;
                    }

                    if mouse_clicked && !was_mouse_pressed {
                        if click_at(&mut state, &mut calc, &mut google) {
                            screen_needs_render = true;
                        }
                    }
                    was_mouse_pressed = mouse_clicked;
                }

                // 2. Check Touchpad / Laptop Trackpad (UEFI Absolute Pointer)
                if !abs_pointer.is_null() {
                    let s = ((*abs_pointer).get_state)(abs_pointer, &mut abs_state);
                    if s == 0 {
                        let mode_ptr = (*abs_pointer).mode;
                        let (min_x, max_x, min_y, max_y) = if !mode_ptr.is_null() && (*mode_ptr).absolute_max_x > (*mode_ptr).absolute_min_x {
                            ((*mode_ptr).absolute_min_x, (*mode_ptr).absolute_max_x, (*mode_ptr).absolute_min_y, (*mode_ptr).absolute_max_y)
                        } else {
                            (0, 32767, 0, 32767)
                        };

                        let span_x = if max_x > min_x { max_x - min_x } else { 1 };
                        let span_y = if max_y > min_y { max_y - min_y } else { 1 };

                        let clamped_x = if abs_state.current_x < min_x {
                            min_x
                        } else if abs_state.current_x > max_x {
                            max_x
                        } else {
                            abs_state.current_x
                        };

                        let clamped_y = if abs_state.current_y < min_y {
                            min_y
                        } else if abs_state.current_y > max_y {
                            max_y
                        } else {
                            abs_state.current_y
                        };

                        let new_x = ((clamped_x - min_x) * (display.width as u64) / span_x) as u32;
                        let new_y = ((clamped_y - min_y) * (display.height as u64) / span_y) as u32;

                        let final_x = if new_x >= display.width - 20 { display.width - 20 } else { new_x };
                        let final_y = if new_y >= display.height - 25 { display.height - 25 } else { new_y };

                        if final_x != state.mouse_x || final_y != state.mouse_y {
                            state.mouse_x = final_x;
                            state.mouse_y = final_y;
                            moved = true;
                        }

                        let is_pressed = (abs_state.active_buttons & 1) != 0;
                        if is_pressed && !was_abs_pressed {
                            if click_at(&mut state, &mut calc, &mut google) {
                                screen_needs_render = true;
                            }
                        }
                        was_abs_pressed = is_pressed;
                    }
                }

                // 3. Check Relative Mouse Pointer (Physical Mouse / PS2)
                if !pointer.is_null() {
                    let ps = ((*pointer).get_state)(pointer, &mut p_state);
                    if ps == 0 {
                        let dx = p_state.relative_movement_x / 30;
                        let dy = p_state.relative_movement_y / 30;
                        if dx != 0 {
                            let nx = state.mouse_x as i32 + dx;
                            state.mouse_x = if nx < 5 { 5 } else if nx > (display.width - 20) as i32 { display.width - 20 } else { nx as u32 };
                            moved = true;
                        }
                        if dy != 0 {
                            let ny = state.mouse_y as i32 + dy;
                            state.mouse_y = if ny < 5 { 5 } else if ny > (display.height - 25) as i32 { display.height - 25 } else { ny as u32 };
                            moved = true;
                        }
                        if p_state.left_button && !was_rel_pressed {
                            if click_at(&mut state, &mut calc, &mut google) {
                                screen_needs_render = true;
                            }
                        }
                        was_rel_pressed = p_state.left_button;
                    }
                }

                // 4. Check Keyboard Strokes
                let s = ((*con_in).read_key_stroke)(con_in, &mut key);
                if s == 0 {
                    // 1. UNIVERSAL CLOSE SHORTCUT: ESCAPE (Esc) OR F4 CLOSES ANY APP INSTANTLY!
                    if key.unicode_char == 27 || key.scan_code == 23 || key.scan_code == 14 {
                        if state.active_app != 0 {
                            state.active_app = 0;
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        } else if state.start_menu_open {
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        }
                    }
                    // 2. When TERMINAL is ACTIVE, handle full shell keyboard typing!
                    else if state.active_app == '4' as u16 {
                        if key.unicode_char == 13 || key.unicode_char == b'\n' as u16 {
                            term.execute(&mut state, &mut google);
                            screen_needs_render = true;
                        } else if key.unicode_char == 8 {
                            if term.input_len > 0 {
                                term.input_len -= 1;
                                screen_needs_render = true;
                            }
                        } else if key.unicode_char >= 32 && key.unicode_char <= 126 {
                            if term.input_len < 40 {
                                term.input_buf[term.input_len] = key.unicode_char as u8;
                                term.input_len += 1;
                                screen_needs_render = true;
                            }
                        }
                    }
                    // 2B. When GOOGLE CHROME is ACTIVE, handle Tab (focus), URL/Search typing, Backspace & Enter!
                    else if state.active_app == '7' as u16 && key.unicode_char != 0 {
                        if key.unicode_char == 9 {
                            let next = if google.focus == ChromeFocus::UrlBar {
                                ChromeFocus::SearchBox
                            } else {
                                ChromeFocus::UrlBar
                            };
                            google.set_focus(next);
                            screen_needs_render = true;
                        } else if key.unicode_char == 13 || key.unicode_char == b'\n' as u16 {
                            google.submit();
                            screen_needs_render = true;
                        } else if key.unicode_char == 8 {
                            google.backspace();
                            screen_needs_render = true;
                        } else if key.unicode_char >= 32 && key.unicode_char <= 126 {
                            if google.focus == ChromeFocus::SearchBox {
                                if let GooglePage::Reader(_) = google.tab().page {
                                    google.open_site(GooglePage::Results);
                                }
                            }
                            google.input_char(key.unicode_char as u8);
                            screen_needs_render = true;
                        }
                    }
                    // 3. ARROW KEYS ALWAYS MOVE THE MOUSE CURSOR AS RELIABLE BACKUP!
                    else if key.scan_code == 1 { // UP
                        if state.mouse_y > 15 { state.mouse_y -= 25; }
                        moved = true;
                    } else if key.scan_code == 2 { // DOWN
                        if state.mouse_y < display.height - 35 { state.mouse_y += 25; }
                        moved = true;
                    } else if key.scan_code == 4 { // LEFT
                        if state.mouse_x > 15 { state.mouse_x -= 25; }
                        moved = true;
                    } else if key.scan_code == 3 { // RIGHT
                        if state.mouse_x < display.width - 25 { state.mouse_x += 25; }
                        moved = true;
                    }
                    // 4. SPACE KEY CLICKS UNDER CURSOR (When outside Terminal/Google)!
                    else if key.unicode_char == b' ' as u16 {
                        if click_at(&mut state, &mut calc, &mut google) {
                            screen_needs_render = true;
                        }
                    }
                    // 5. When CALCULATOR is ACTIVE, handle full real calculation math keys!
                    else if state.active_app == '3' as u16 {
                        let ch = key.unicode_char as u8;
                        if ch >= b'0' && ch <= b'9' {
                            calc.input_digit(ch - b'0');
                            screen_needs_render = true;
                        } else if ch == b'+' || ch == b'-' || ch == b'*' || ch == b'/' {
                            calc.input_op(ch);
                            screen_needs_render = true;
                        } else if ch == b'=' || key.unicode_char == 13 || key.unicode_char == b'\n' as u16 {
                            calc.calculate();
                            screen_needs_render = true;
                        } else if key.unicode_char == 8 {
                            calc.backspace();
                            screen_needs_render = true;
                        } else if ch == b'c' || ch == b'C' {
                            calc.clear();
                            screen_needs_render = true;
                        }
                    }
                    // 6. When WI-FI CENTER is ACTIVE, 1-4 selects network, 5 disconnects!
                    else if state.active_app == '2' as u16 && (key.unicode_char >= '1' as u16 && key.unicode_char <= '5' as u16) {
                        if key.unicode_char == '1' as u16 {
                            state.wifi_connected = true;
                            state.wifi_hotspot_id = 1;
                        } else if key.unicode_char == '2' as u16 {
                            state.wifi_connected = true;
                            state.wifi_hotspot_id = 2;
                        } else if key.unicode_char == '3' as u16 {
                            state.wifi_connected = true;
                            state.wifi_hotspot_id = 3;
                        } else if key.unicode_char == '4' as u16 {
                            state.wifi_connected = true;
                            state.wifi_hotspot_id = 4;
                        } else if key.unicode_char == '5' as u16 {
                            state.wifi_connected = false;
                            state.wifi_hotspot_id = 0;
                        }
                        screen_needs_render = true;
                    }
                    // 7. FAST APPLICATION SHORTCUTS (L, W, C, T, S, R, and 1-6):
                    else {
                        // [L] -> Laptop / This PC
                        if key.unicode_char == 'l' as u16 || key.unicode_char == 'L' as u16
                           || key.unicode_char == '1' as u16 {
                            state.active_app = '1' as u16;
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        }
                        // [W] -> Wi-Fi & Hotspots
                        else if key.unicode_char == 'w' as u16 || key.unicode_char == 'W' as u16
                                || key.unicode_char == '2' as u16 {
                            state.active_app = '2' as u16;
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        }
                        // [C] -> Calculator
                        else if key.unicode_char == 'c' as u16 || key.unicode_char == 'C' as u16 {
                            state.active_app = '3' as u16;
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        }
                        // [T] -> Terminal
                        else if key.unicode_char == 't' as u16 || key.unicode_char == 'T' as u16
                                || key.unicode_char == '4' as u16 {
                            state.active_app = '4' as u16;
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        }
                        // [S] -> Settings
                        else if key.unicode_char == 's' as u16 || key.unicode_char == 'S' as u16
                                || key.unicode_char == '5' as u16 {
                            state.active_app = '5' as u16;
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        }
                        // [R] -> Research Paper
                        else if key.unicode_char == 'r' as u16 || key.unicode_char == 'R' as u16
                                || key.unicode_char == '6' as u16 {
                            state.active_app = '6' as u16;
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        }
                        // [G] -> Google Chrome & Search
                        else if key.unicode_char == 'g' as u16 || key.unicode_char == 'G' as u16
                                || key.unicode_char == '7' as u16 {
                            state.active_app = '7' as u16;
                            state.start_menu_open = false;
                            screen_needs_render = true;
                        }
                        // [Tab] -> Toggle Start Menu
                        else if key.unicode_char == 9 {
                            state.start_menu_open = !state.start_menu_open;
                            screen_needs_render = true;
                        }
                    }
                }

                // 5. Blit screen or dirty-rect cursor update
                if screen_needs_render {
                    render_os(&display, &state, &term, &calc, &google);
                    mouse_buf.has_saved = false;
                    mouse_buf.draw(&display, state.mouse_x, state.mouse_y);
                } else if moved {
                    mouse_buf.draw(&display, state.mouse_x, state.mouse_y);
                }
            }
        }
    }

    loop {}
}
