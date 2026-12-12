//! `membw` — print the §2.8 memory-bandwidth table (text + JSON).
use svgterm_kernel::membw;

fn main() {
    let points = membw::run(membw::DEFAULT_SIZES, 5);
    println!(
        "{:>10} {:>10} {:>10} {:>10}",
        "bytes", "read", "write", "copy"
    );
    for p in &points {
        println!(
            "{:>10} {:>9.3}G {:>9.3}G {:>9.3}G",
            p.bytes, p.read_gbps, p.write_gbps, p.copy_gbps
        );
    }
    println!();
    println!("{}", membw::to_json(&points));
}
