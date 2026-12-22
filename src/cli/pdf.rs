//! A small PDF writer: pictures cut from a table's, with its words behind them so that they can
//! be found and copied.

use std::io::Write;

use flate2::Compression;
use flate2::write::ZlibEncoder;

/// A4 on its side or upright, in points.
pub const A4: [f32; 2] = [595.0, 842.0];

/// Part of a page: a picture, and where its lower left corner goes.
pub struct Picture {
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub pixels: [u32; 2],
    /// Red, green and blue, row by row from the top.
    pub rgb: Vec<u8>,
}

pub struct Word {
    pub text: String,
    pub at: [f32; 2],
    pub size: f32,
    /// Drawn rather than lying unseen behind a picture.
    pub shown: bool,
}

#[derive(Default)]
pub struct Page {
    pub size: [f32; 2],
    pub pictures: Vec<Picture>,
    pub words: Vec<Word>,
}

/// Text in the letters a PDF's own fonts have.
fn letters(s: &str) -> Vec<u8> {
    const MORE: [(char, u8); 20] = [
        ('€', 0x80),
        ('…', 0x85),
        ('Š', 0x8A),
        ('Œ', 0x8C),
        ('Ž', 0x8E),
        ('‘', 0x91),
        ('’', 0x92),
        ('“', 0x93),
        ('”', 0x94),
        ('•', 0x95),
        ('–', 0x96),
        ('—', 0x97),
        ('™', 0x99),
        ('š', 0x9A),
        ('œ', 0x9C),
        ('ž', 0x9E),
        ('Ÿ', 0x9F),
        ('−', b'-'),
        ('\u{202f}', b' '),
        ('\u{2009}', b' '),
    ];
    (s.chars())
        .map(|c| match (c, u32::from(c)) {
            (_, n @ (0x20..=0x7E | 0xA0..=0xFF)) => n as u8,
            _ => (MORE.iter().find(|(m, _)| *m == c)).map_or(b'?', |(_, b)| *b),
        })
        .collect()
}

/// Text as a page writes it, in brackets.
fn quoted(s: &str) -> Vec<u8> {
    let mut out = vec![b'('];
    for b in letters(s) {
        if b"()\\".contains(&b) {
            out.push(b'\\');
        }
        out.push(b);
    }
    out.push(b')');
    out
}

fn packed(bytes: &[u8]) -> Vec<u8> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    let done = z.write_all(bytes).and_then(|()| z.finish());
    done.expect("memory takes any number of bytes")
}

struct Out {
    bytes: Vec<u8>,
    /// Where each object starts. The first is number 1.
    starts: Vec<usize>,
}

impl Out {
    fn object(&mut self, n: usize, body: &[u8]) {
        self.starts[n - 1] = self.bytes.len();
        self.bytes.extend(format!("{n} 0 obj\n").bytes());
        self.bytes.extend(body);
        self.bytes.extend(b"\nendobj\n");
    }

    fn stream(&mut self, n: usize, about: &str, bytes: &[u8]) {
        let packed = packed(bytes);
        let mut body = format!(
            "<< {about} /Filter /FlateDecode /Length {} >>\nstream\n",
            packed.len()
        )
        .into_bytes();
        body.extend(packed);
        body.extend(b"\nendstream");
        self.object(n, &body);
    }
}

pub fn write(title: &str, pages: &[Page]) -> Vec<u8> {
    // The catalog, the list of pages, the font and what it's about; then each page with its
    // content and pictures.
    const FIXED: usize = 4;
    let mut next = FIXED + 1;
    let mut numbers = Vec::new();
    for p in pages {
        numbers.push(next);
        next += 2 + p.pictures.len();
    }
    let mut out = Out {
        bytes: b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n".to_vec(),
        starts: vec![0; next - 1],
    };
    out.object(1, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = numbers.iter().map(|n| format!("{n} 0 R")).collect();
    let kids = format!(
        "<< /Type /Pages /Count {} /Kids [{}] >>",
        pages.len(),
        kids.join(" ")
    );
    out.object(2, kids.as_bytes());
    out.object(
        3,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    let mut about = b"<< /Producer (Tables) /Title ".to_vec();
    about.extend(quoted(title));
    about.extend(b" >>");
    out.object(4, &about);
    for (page, n) in pages.iter().zip(&numbers) {
        let first = n + 2;
        let named: Vec<String> = (0..page.pictures.len())
            .map(|i| format!("/I{i} {} 0 R", first + i))
            .collect();
        let [w, h] = page.size;
        let body = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Contents {} 0 R \
             /Resources << /Font << /F 3 0 R >> /XObject << {} >> >> >>",
            n + 1,
            named.join(" ")
        );
        out.object(*n, body.as_bytes());
        let mut content = Vec::new();
        let words = |shown: bool, content: &mut Vec<u8>| {
            // 3 draws nothing, and is still there to find.
            let mode = if shown { "0.45 g 0 Tr" } else { "3 Tr" };
            content.extend(format!("BT {mode}\n").bytes());
            for word in page.words.iter().filter(|w| w.shown == shown) {
                let [x, y] = word.at;
                content.extend(format!("/F {:.2} Tf 1 0 0 1 {x:.2} {y:.2} Tm ", word.size).bytes());
                content.extend(quoted(&word.text));
                content.extend(b" Tj\n");
            }
            content.extend(b"ET\n");
        };
        words(false, &mut content);
        for (i, p) in page.pictures.iter().enumerate() {
            let ([x, y], [w, h]) = (p.at, p.size);
            content.extend(format!("q {w:.3} 0 0 {h:.3} {x:.3} {y:.3} cm /I{i} Do Q\n").bytes());
        }
        words(true, &mut content);
        out.stream(n + 1, "", &content);
        for (i, p) in page.pictures.iter().enumerate() {
            let [w, h] = p.pixels;
            let about = format!(
                "/Type /XObject /Subtype /Image /Width {w} /Height {h} \
                 /ColorSpace /DeviceRGB /BitsPerComponent 8"
            );
            out.stream(first + i, &about, &p.rgb);
        }
    }
    let at = out.bytes.len();
    let count = out.starts.len() + 1;
    let mut tail = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for s in &out.starts {
        tail.push_str(&format!("{s:010} 00000 n \n"));
    }
    tail.push_str(&format!(
        "trailer\n<< /Size {count} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{at}\n%%EOF\n"
    ));
    out.bytes.extend(tail.bytes());
    out.bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_keeps_its_brackets_and_its_euros() {
        assert_eq!(quoted("€ (5)"), b"(\x80 \\(5\\))");
        assert_eq!(quoted("−3 Ω"), b"(-3 ?)");
    }

    #[test]
    fn every_object_is_where_the_file_says() {
        let page = Page {
            size: A4,
            pictures: vec![Picture {
                at: [0.0, 0.0],
                size: [10.0, 10.0],
                pixels: [1, 1],
                rgb: vec![1, 2, 3],
            }],
            words: Vec::new(),
        };
        let pdf = write("T", &[page]);
        let find = |what: &[u8]| pdf.windows(what.len()).position(|w| w == what).unwrap();
        let xref = find(b"xref\n0 8\n") + b"xref\n0 8\n".len() + 20;
        for n in 1..=7 {
            let line = &pdf[xref + (n - 1) * 20..][..10];
            let at: usize = std::str::from_utf8(line).unwrap().parse().unwrap();
            assert!(pdf[at..].starts_with(format!("{n} 0 obj").as_bytes()));
        }
    }
}
