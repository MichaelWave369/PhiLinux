use philinux::contract as c;
use std::io::{self, Read};
fn main() {
    if let Err(err) = invoke() {
        eprintln!("{err}");
        std::process::exit(2);
    }
}
fn invoke() -> Result<(), Box<dyn std::error::Error>> {
    let v: Vec<_> = std::env::args().skip(1).collect();
    match v.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["doctor"] | ["doctor", "--json"] => println!("{}", c::doctor()),
        ["plan"] | ["exec"] => {
            let mut bytes = Vec::new();
            io::stdin().take(65_537).read_to_end(&mut bytes)?;
            let request = c::handle(&bytes)?;
            let plan = c::plan(&request, "none")?;
            if v[0] == "plan" {
                println!("{}", serde_json::to_string(&plan)?);
            } else {
                println!("{}", serde_json::to_string(&c::refusal(&plan)?)?);
            }
        }
        ["vfs", "initial"] => {
            use std::io::Write;
            io::stdout().lock().write_all(&philinux::vfs::Vfs::new().to_bytes()?)?;
        }
        ["vfs", "run", args @ ..] if !args.is_empty() => {
            use std::io::Write;
            let mut bytes = Vec::new();
            io::stdin().take(5 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
            let mut fs = philinux::vfs::Vfs::from_bytes(&bytes)?;
            let argv: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
            let out = fs.run(&argv, &[]).ok_or("UNSUPPORTED_VFS_COMMAND")??;
            eprintln!("{}", serde_json::json!({"class":"SIMULATED","outcome":"COMPLETED","verification":"OBSERVED","stdout_bytes":out}));
            io::stdout().lock().write_all(&fs.to_bytes()?)?;
        }
        ["shell", line] => {
            let mut sh = philinux::shell::Shell::default();
            let r = sh.execute(line)?;
            println!("{}", serde_json::json!({"class":"SIMULATED","outcome":if r.status==0 {"COMPLETED"} else {"FAILED"},"verification":"OBSERVED","status":r.status,"stdout":String::from_utf8_lossy(&r.stdout),"stderr":String::from_utf8_lossy(&r.stderr)}));
        }
        _ => return Err("usage: philinux doctor [--json] | plan | exec (JSON on stdin) | vfs initial | vfs run ARGV (snapshot on stdin)".into()),
    }
    Ok(())
}
