//! Which picture comes next: an IDR picture or one predicted from the
//! picture before it, and the numbers its headers carry.

/// `log2_max_frame_num` of the H.264 streams written here.
pub const LOG2_MAX_FRAME_NUM: u32 = 8;
/// `log2_max_pic_order_cnt_lsb` of the streams written here.
pub const LOG2_MAX_POC_LSB: u32 = 8;

/// One picture of the stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Picture {
    /// Whether it is an IDR picture, which starts a group of pictures.
    pub idr: bool,
    /// Pictures since the IDR picture that started its group.
    pub number: u32,
    /// `idr_pic_id`: two IDR pictures in a row differ.
    pub idr_pic_id: u16,
}

impl Picture {
    /// `frame_num` of H.264.
    pub const fn frame_num(self) -> u32 {
        self.number % (1 << LOG2_MAX_FRAME_NUM)
    }

    /// The picture order count of H.264, two per frame.
    pub const fn h264_poc(self) -> i32 {
        self.number.wrapping_mul(2).cast_signed()
    }

    /// The picture order count of HEVC, one per picture.
    pub const fn hevc_poc(self) -> i32 {
        self.number.cast_signed()
    }
}

/// The low bits of a picture order count a slice header carries.
pub const fn poc_lsb(poc: i32) -> u32 {
    poc.cast_unsigned() % (1 << LOG2_MAX_POC_LSB)
}

/// Longest group of pictures, where the order counts still fit 32 bits.
pub const MAX_INTERVAL: u32 = 1 << 30;

/// The running group of pictures.
#[derive(Debug, Clone)]
pub struct Gop {
    interval: u32,
    next: u32,
    idr_pic_id: u16,
}

impl Gop {
    /// Groups of `interval` pictures; 0 makes every picture an IDR one, as
    /// the port says (ADR-0097).
    pub fn new(interval: u32) -> Self {
        Self {
            interval: interval.clamp(1, MAX_INTERVAL),
            next: 0,
            idr_pic_id: 0,
        }
    }

    /// Pictures from one IDR picture to the next.
    pub const fn interval(&self) -> u32 {
        self.interval
    }

    /// The picture that comes next, an IDR one when `keyframe`.
    pub const fn peek(&self, keyframe: bool) -> Picture {
        let idr = keyframe || self.next == 0 || self.next >= self.interval;
        Picture {
            idr,
            number: if idr { 0 } else { self.next },
            idr_pic_id: self.idr_pic_id,
        }
    }

    /// `picture` was handed to the encoder.
    pub const fn submitted(&mut self, picture: Picture) {
        self.next = picture.number + 1;
        if picture.idr {
            self.idr_pic_id = (self.idr_pic_id + 1) % 2;
        }
    }

    /// Start again with an IDR picture.
    pub const fn restart(&mut self) {
        self.next = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(gop: &mut Gop, requests: &[bool]) -> Vec<Picture> {
        requests
            .iter()
            .map(|&keyframe| {
                let picture = gop.peek(keyframe);
                gop.submitted(picture);
                picture
            })
            .collect()
    }

    #[test]
    fn an_idr_picture_comes_at_the_interval_and_on_request() {
        let mut gop = Gop::new(3);
        let pictures = run(
            &mut gop,
            &[false, false, false, false, false, true, false, false, false],
        );
        let idr: Vec<bool> = pictures.iter().map(|picture| picture.idr).collect();
        assert_eq!(
            idr,
            [true, false, false, true, false, true, false, false, true],
            "a request starts the interval again"
        );
        let numbers: Vec<u32> = pictures.iter().map(|picture| picture.number).collect();
        assert_eq!(numbers, [0, 1, 2, 0, 1, 0, 1, 2, 0]);
        let ids: Vec<u16> = pictures
            .iter()
            .filter(|picture| picture.idr)
            .map(|picture| picture.idr_pic_id)
            .collect();
        assert_eq!(ids, [0, 1, 0, 1]);
    }

    #[test]
    fn a_picture_that_was_refused_comes_again() {
        let gop = Gop::new(3);
        assert_eq!(gop.peek(false), gop.peek(false));
    }

    #[test]
    fn every_picture_is_idr_without_an_interval() {
        let mut gop = Gop::new(0);
        assert!(run(&mut gop, &[false; 4]).iter().all(|picture| picture.idr));
    }

    #[test]
    fn the_numbers_wrap_where_the_headers_do() {
        let picture = Picture {
            idr: false,
            number: 257,
            idr_pic_id: 0,
        };
        assert_eq!(picture.frame_num(), 1);
        assert_eq!(picture.h264_poc(), 514);
        assert_eq!(poc_lsb(picture.h264_poc()), 2);
        assert_eq!(poc_lsb(picture.hevc_poc()), 1);
    }
}
