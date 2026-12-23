use anyhow::Result;
use parking_engine::{collect, index, looks::Looks, looks::SEEN, market, measure, refresh};

const HELP: &str = "parking: how busy parking lots look from space

  parking gates [DB]      run the safety checks on the raw readings
  parking refresh [DB]    rebuild what the app shows, and store the month's forecast when it is time
  parking collect [START] fetch new radar passes for the fixed stores (default: the last 45 days)
  parking measure LAT LON read any parking lot now and print its last evenings

Files are taken from the folder above app/ unless PARKING_DATA says otherwise.";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = std::env::var("PARKING_DATA").unwrap_or_else(|_| "..".into());
    let signal = args.get(1).cloned().unwrap_or(format!("{data}/signal.db"));
    match args.first().map(String::as_str) {
        Some("gates") => {
            let raw = Looks::load(&signal)?;
            println!("{} readings, {} areas, {} stores left out as rebuilt", raw.rows.len(), raw.cells.len(), raw.rebuilt().len());
            let looks = raw.clean();
            report("All areas", &looks);
            let fair = looks.filter(|r| !SEEN.contains(&looks.cells[r.cell as usize].as_str()));
            if fair.rows.iter().map(|r| r.cell).collect::<std::collections::HashSet<_>>().len() >= index::MIN_CELLS {
                report("Fair test: only areas not used to set the rules", &fair);
            }
        }
        Some("refresh") => {
            let checks = refresh::run(&signal, &format!("{data}/lots.json"), "app.db")?;
            println!("rebuilt from {} areas; readings hold steady: {}", checks.areas, checks.drift.is_some_and(|d| d.pass));
            println!("{}", market::freeze("app.db", &Looks::load(&signal)?.clean())?);
        }
        Some("collect") => {
            let failed = collect::run(&format!("{data}/signal.db"), &format!("{data}/lots.json"), args.get(1).cloned())?;
            anyhow::ensure!(failed == 0, "{failed} requests failed; run it again to retry them");
        }
        Some("measure") if args.len() == 3 => {
            let id = measure::add("app.db", args[2].parse()?, args[1].parse()?, None)?;
            measure::start_worker("app.db".into());
            let lot = loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let lot = measure::one("app.db", id)?;
                eprint!("\r{} of {} passes ", lot.progress, lot.total);
                if matches!(lot.status.as_str(), "ready" | "failed") {
                    break lot;
                }
            };
            println!("\n{} ({} m²): {}{}", lot.name, lot.lot_m2, lot.status, lot.error.map(|e| format!(", {e}")).unwrap_or_default());
            for e in lot.evenings.iter().rev().take(10) {
                println!("  {}  {:+.2} dB  {} {}", &e.taken[..10], e.db, e.label, e.holiday.unwrap_or(""));
            }
        }
        _ => println!("{HELP}"),
    }
    Ok(())
}

fn report(title: &str, looks: &Looks) {
    let (_, _, g) = index::gates(looks);
    println!("\n{title} ({} areas)", g.areas);
    let verdict = |ok| if ok { "PASS" } else { "not passed" };
    if let Some(s) = g.saturday {
        println!("  Saturday minus midweek   {:+.3} dB, 95% range {:+.3} to {:+.3}   {}", s.db, s.db - 1.96 * s.se, s.db + 1.96 * s.se, verdict(s.pass));
    }
    match g.drift {
        Some(d) => {
            println!("  Roof drift               {:.3} dB, limit 0.030 (lots move {:.3})", d.roof_sd, d.lot_sd);
            println!("  Random halves agree      lots {:.2}, roofs {:.2}", d.split_lot, d.split_roof);
            println!("  Readings hold steady     {}", verdict(d.pass));
        }
        None => println!("  Drift                    needs more history"),
    }
}
