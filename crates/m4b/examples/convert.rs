//! The engine from the command line, for measuring and trying out:
//! `convert <in.m4b> <out.m4b> <lc|he|xhe> <kbit/s> [1|2] [LUFS]`, `convert make <out.m4b> <minutes>`

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use m4b::Book;
use m4b::convert::{Conversion, measure};
use m4b::save::{Changes, save};
use m4b::settings::Settings;
use m4b::sound::Format;
use m4b::testing::{Recipe, make};
use m4b::work::Control;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arg = |i: usize| args.get(i).map(String::as_str);
    if arg(0) == Some("make") {
        let seconds = arg(2).ok_or("minutes?")?.parse::<f32>()? * 60.0;
        make(
            Path::new(arg(1).ok_or("target?")?),
            &Recipe { seconds, channels: 1, kbits: 96, ..Recipe::default() },
        )?;
        return Ok(());
    }
    let book = Book::open(Path::new(arg(0).ok_or("source?")?))?;
    let target = Path::new(arg(1).ok_or("target?")?);
    let format = match arg(2) {
        Some("lc") => Format::AacLc,
        Some("he") => Format::HeAac,
        Some("xhe") => Format::XheAac,
        _ => return Err("lc, he or xhe?".into()),
    };
    let settings = Settings {
        format,
        kbits: arg(3).ok_or("kbit/s?")?.parse()?,
        channels: arg(4).map(str::parse).transpose()?,
        sample_rate: None,
        loudness: arg(5).map(str::parse).transpose()?,
    };
    let cancel = AtomicBool::new(false);
    let threads = std::thread::available_parallelism()?.get().saturating_sub(1).max(1);
    let control = Control { threads, on_thread: &|| {}, progress: &|_| {}, cancel: &cancel };
    let source = book.source()?;
    let plan = settings.plan(source.sound)?;
    let seconds = source.sound.seconds();

    let begin = Instant::now();
    let needed = plan.format == Format::XheAac || plan.loudness.is_some();
    let levels = needed.then(|| measure(source, plan.channels, &control)).transpose()?;
    let measured = begin.elapsed().as_secs_f64();
    let conversion = Conversion::new(source, plan, levels.as_ref())?;
    let changes = Changes { sound: Some(conversion), ..Changes::default() };
    let folder = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let finished = save(&book, &changes, folder, "M4B Easy Edit", &control)?;
    let all = begin.elapsed().as_secs_f64();
    println!(
        "{plan:?}\n{:.1} min in {all:.1} s = {:.0} x ({measured:.1} s of it measuring), {:.1} MB, announced {:.1} MB, damaged {}",
        seconds / 60.0,
        seconds / all,
        finished.bytes as f64 / 1e6,
        plan.bytes(seconds) as f64 / 1e6,
        finished.damaged
    );
    finished.name(target, true)?;
    Ok(())
}
