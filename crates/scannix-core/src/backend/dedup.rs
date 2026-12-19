//! One scanner, several drivers: a USB scanner behind `ipp-usb` shows up as eSCL *and* through
//! its SANE backend; SANE's own `escl`/`airscan` backends repeat network scanners we already
//! talk to directly. The native eSCL entry wins; the others are kept as "other drivers".

use crate::model::{ScannerInfo, Transport};

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

/// The host of a SANE device name that carries a URL, e.g. `escl:http://192.0.2.7:80` → `192.0.2.7`.
fn host_of(dev: &str) -> Option<String> {
    let i = dev.find("://")?;
    let u = reqwest::Url::parse(&dev[dev[..i].rfind(':').map_or(0, |c| c + 1)..]).ok()?;
    u.host_str().map(|h| h.trim_matches(['[', ']']).to_string())
}

/// Mark SANE entries that duplicate an eSCL entry (sets `duplicate_of`).
pub fn mark_duplicates(list: &mut [ScannerInfo]) {
    let escl: Vec<(String, String, Option<String>)> = list
        .iter()
        .filter(|d| d.transport == Transport::Escl)
        .map(|d| (d.id.clone(), norm(&d.name), d.address.clone()))
        .collect();
    if escl.is_empty() {
        return;
    }
    for d in list.iter_mut().filter(|d| d.transport == Transport::Sane) {
        let dev = d.address.clone().unwrap_or_default();
        let sane_name = norm(&format!("{} {}", d.manufacturer, d.model));
        let via_escl_backend = dev.starts_with("escl:") || dev.starts_with("airscan:");
        let dev_host = host_of(&dev);
        // Exact matches only: names and addresses come from the devices themselves, and a loose
        // match would let one device hide another.
        let hit = escl.iter().find(|(_, name, addr)| {
            let same_addr = matches!((addr.as_deref(), dev_host.as_deref()), (Some(a), Some(h)) if !a.is_empty() && a.eq_ignore_ascii_case(h));
            let same_model = sane_name.len() >= 4 && *name == sane_name;
            same_addr || same_model
        });
        match hit {
            Some((id, _, _)) => d.duplicate_of = Some(id.clone()),
            // SANE's eSCL bridges for a device we didn't find natively: point at the first eSCL
            // entry only if there is exactly one, otherwise keep it usable on its own.
            None if via_escl_backend && escl.len() == 1 => d.duplicate_of = Some(escl[0].0.clone()),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ScannerStatus;

    fn dev(id: &str, t: Transport, make: &str, model: &str, addr: &str) -> ScannerInfo {
        ScannerInfo {
            id: id.into(),
            name: format!("{make} {model}"),
            manufacturer: make.into(),
            model: model.into(),
            transport: t,
            address: Some(addr.into()),
            status: ScannerStatus::Idle,
            duplicate_of: None,
        }
    }

    #[test]
    fn sane_twin_of_an_escl_scanner_is_marked() {
        let mut l = vec![
            dev("escl:abc", Transport::Escl, "Example", "MF-4200", "USB (ipp-usb, port 60000)"),
            dev("sane:exusb:libusb:001:004", Transport::Sane, "Example", "MF-4200", "exusb:libusb:001:004"),
            dev("sane:escl:http://192.0.2.10:80", Transport::Sane, "ESCL", "Other MFP", "escl:http://192.0.2.10:80"),
            dev("sane:plustek:libusb:001:007", Transport::Sane, "Plustek", "OpticSlim", "plustek:libusb:001:007"),
            dev("escl:def", Transport::Escl, "Example", "Net-9", "192.0.2.10"),
        ];
        mark_duplicates(&mut l);
        assert_eq!(l[1].duplicate_of.as_deref(), Some("escl:abc"));
        assert_eq!(l[2].duplicate_of.as_deref(), Some("escl:def"), "same address");
        assert_eq!(l[3].duplicate_of, None, "a scanner only SANE knows stays");
        assert!(l[0].duplicate_of.is_none() && l[4].duplicate_of.is_none());
    }

    #[test]
    fn a_network_name_cannot_hide_a_usb_scanner() {
        let mut l = vec![
            dev("escl:evil", Transport::Escl, "", "-", "192.0.2.7"),
            dev("escl:evil2", Transport::Escl, "Plustek", "OpticSlim 2", "192.0.2.6"),
            dev("sane:plustek:libusb:001:007", Transport::Sane, "Plustek", "OpticSlim", "plustek:libusb:001:007"),
            dev("sane:escl:http://192.0.2.66:80", Transport::Sane, "ESCL", "X", "escl:http://192.0.2.66:80"),
        ];
        mark_duplicates(&mut l);
        assert_eq!(l[2].duplicate_of, None, "neither an empty nor a longer name matches");
        assert_eq!(l[3].duplicate_of, None, "192.0.2.66 is not 192.0.2.6");
    }

    #[test]
    fn nothing_changes_without_escl_devices() {
        let mut l = vec![dev("sane:test:0", Transport::Sane, "Noname", "frontend-tester", "test:0")];
        mark_duplicates(&mut l);
        assert!(l[0].duplicate_of.is_none());
    }
}
