//! Regenerates `po/blindradio-android.pot`: this crate's texts and blindradio-core's.
//! `cargo run --example gen_pot`. Needs xgettext.

use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
	let root = Path::new(env!("CARGO_MANIFEST_DIR"));
	patois_build::gen_pot(root, root.join("po"), env!("CARGO_PKG_NAME"))
}
