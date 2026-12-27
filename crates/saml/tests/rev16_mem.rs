//! F4: one huge base64 SAMLResponse must not allocate hundreds of megabytes in
//! the pre-scan before the library's own size limit stops it.

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime};

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use twb_saml::{check_response, MemoryStore, Settings};

struct CountingAllocator;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn record_alloc(size: usize) {
    let now = CURRENT.fetch_add(size, Ordering::Relaxed) + size;
    let mut peak = PEAK.load(Ordering::Relaxed);
    while now > peak {
        match PEAK.compare_exchange_weak(peak, now, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => break,
            Err(actual) => peak = actual,
        }
    }
}

fn record_free(size: usize) {
    CURRENT.fetch_sub(size, Ordering::Relaxed);
}

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record_alloc(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        record_free(layout.size());
        unsafe { System.dealloc(ptr, layout) };
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if !new_ptr.is_null() {
            if new_size >= layout.size() {
                record_alloc(new_size - layout.size());
            } else {
                record_free(layout.size() - new_size);
            }
        }
        new_ptr
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const IDP_ENTITY: &str = "https://idp.example.test/metadata";

fn now() -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_768_478_400)
}

fn data(name: &str) -> String {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(&path).unwrap_or_else(|err| panic!("cannot read {path}: {err}"))
}

fn settings() -> Settings {
    Settings {
        base_url: "https://sp.example.test".into(),
        idp_entity_id: IDP_ENTITY.into(),
        idp_sso_url: "https://idp.example.test/sso".into(),
        idp_x509_certs: vec![data("idp_cert.pem")],
        ..Settings::default()
    }
}

#[test]
fn rev16_huge_answer_allocates_little_in_the_prescan() {
    let mut xml = String::from(
        "<samlp:Response xmlns:samlp=\"urn:oasis:names:tc:SAML:2.0:protocol\" \
         xmlns:saml=\"urn:oasis:names:tc:SAML:2.0:assertion\">",
    );
    while xml.len() < 14_000_000 {
        xml.push_str("<a/>");
    }
    xml.push_str("</samlp:Response>");
    let encoded = STANDARD.encode(xml.as_bytes());
    println!(
        "F4 xml bytes={} base64 bytes={} elements~{}",
        xml.len(),
        encoded.len(),
        (xml.len() - 160) / 4
    );
    let fields = vec![("SAMLResponse".to_string(), encoded)];
    let mut store = MemoryStore::at_fixed(now());
    let settings = settings();
    let baseline = CURRENT.load(Ordering::Relaxed);
    PEAK.store(baseline, Ordering::Relaxed);
    let started = Instant::now();
    let result = check_response(&settings, None, &fields, &mut store, now());
    let elapsed = started.elapsed();
    let peak = PEAK.load(Ordering::Relaxed).saturating_sub(baseline);
    println!(
        "F4 peak_alloc_bytes_above_baseline={peak} (MiB {:.1}) elapsed={elapsed:?} outcome={result:?}",
        peak as f64 / (1024.0 * 1024.0)
    );
    assert!(result.is_err(), "the huge answer must be refused");
    assert!(
        peak < 8 * 1024 * 1024,
        "the pre-scan allocated {peak} bytes above baseline; it must refuse the oversized answer first"
    );
    assert!(
        elapsed < Duration::from_millis(300),
        "the huge answer took {elapsed:?}"
    );
}
