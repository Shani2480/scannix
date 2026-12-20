//! Writes sample PDFs from mock pages to a folder, for checking with PDF tools:
//! `cargo run -p scannix-core --example export_sample -- <folder>`.
use scannix_core::backend::mock::render::{SideContent, render_sheet_side};
use scannix_core::export::pdf::{PdfPage, encode, write};
use scannix_core::imaging::ocr::Word;
use scannix_core::model::PdfCompression;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("folder"));
    let page = render_sheet_side(&SideContent::Text { title: "Energy bill".into(), page: 1 }, 100, 3, 0.0);
    for (name, c) in [("jpeg", PdfCompression::Jpeg), ("lossless", PdfCompression::Lossless), ("fax", PdfCompression::Ccitt)] {
        let words = vec![Word { text: "ENERGY".into(), left: 86, top: 98, width: 120, height: 16, line: 1 }, Word { text: "BILL".into(), left: 215, top: 98, width: 70, height: 16, line: 1 }];
        let pages = vec![
            PdfPage { image: encode(&page, false, c, 80).unwrap(), size_pt: (595.0, 842.0), words },
            PdfPage { image: encode(&page, true, c, 80).unwrap(), size_pt: (595.0, 842.0), words: vec![] },
        ];
        std::fs::write(dir.join(format!("{name}.pdf")), write(&pages, &[("Bills".into(), 0), ("Letters".into(), 1)], "Sample", "Scannix")).unwrap();
    }
}
