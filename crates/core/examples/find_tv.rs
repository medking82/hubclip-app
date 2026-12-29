fn main() -> anyhow::Result<()> {
    use hubclip_core::discover::tvs;
    use std::time::{Duration, Instant};

    let start = Instant::now();
    let found = tvs(Duration::from_secs(3))?;
    if found.is_empty() {
        println!("No LG TVs found.");
    }
    for tv in found {
        println!("{} ({})", tv.name, tv.address);
    }
    println!("Search took {:.2?}.", start.elapsed());
    Ok(())
}
