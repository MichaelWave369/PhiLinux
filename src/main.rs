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
        ["sim", line] => {
            use philinux::{pipeline, shell, vfs};
            let r = pipeline::execute(line, &mut shell::Shell::default(), &mut vfs::Vfs::new(), pipeline::PipelineLimits::default(), || false)?;
            let stages: Vec<_> = r.stages.iter().map(|s|serde_json::json!({"class":s.classification,"stage":s.stage,"job":s.job,"command":s.command,"status":s.status,"stdin_bytes":s.stdin_bytes,"stdout_bytes":s.stdout_bytes,"stderr_bytes":s.stderr_bytes})).collect();
            println!("{}", serde_json::json!({"class":"SIMULATED","outcome":if r.terminal.status==0 {"COMPLETED"} else {"FAILED"},"verification":"OBSERVED","status":r.terminal.status,"stdout":String::from_utf8_lossy(&r.terminal.stdout),"stderr":String::from_utf8_lossy(&r.terminal.stderr),"stages":stages}));
        }
        ["native", op] => {
            let mut bytes=Vec::new();
            io::stdin().take(65537).read_to_end(&mut bytes)?;
            println!("{}",serde_json::to_string(&philinux::native::run(op,&bytes,false))?);
        }
        #[cfg(feature = "wasm-fixture")]
        ["wasm", "qualify-fixture"] => {
            let r=philinux::wasm_runtime::qualify_builtin()?;
            println!("{}",serde_json::json!({"class":"WASM_EXECUTED","outcome":"COMPLETED","verification":"CONFORMANCE_PASSED","evidence":r}));
        }
        #[cfg(not(feature = "wasm-fixture"))]
        ["wasm", "qualify-fixture"] => println!("{}",serde_json::json!({"class":"UNSUPPORTED","outcome":"UNAVAILABLE","verification":"NOT_EXECUTED","reason":"FEATURE_NOT_BUILT"})),
        ["jobs", "fixture"] => println!("{}",philinux::jobs::demo()),
        ["kernel", "doctor"] => println!("{}",serde_json::json!({"class":"UNSUPPORTED","status":philinux::kernel::capability(),"verification":"NOT_EXECUTED"})),
        ["workspace", "create", root, space] => {
            let s=philinux::workspaces::Store::open(root,|b|philinux::vfs::Vfs::from_bytes(b).is_ok())?;
            s.create("local-user",space)?;
            println!("{}",serde_json::json!({"class":"SIMULATED","workspace":space,"status":"CREATED"}));
        }
        ["workspace", "list", root] => {
            let s=philinux::workspaces::Store::open(root,|b|philinux::vfs::Vfs::from_bytes(b).is_ok())?;
            println!("{}",serde_json::to_string(&s.list("local-user")?)?);
        }
        ["snapshot","create",root,space,label] => {
            let s=philinux::workspaces::Store::open(root,|b|philinux::vfs::Vfs::from_bytes(b).is_ok())?;
            let mut data=Vec::new();
            io::stdin().take(16_385).read_to_end(&mut data)?;
            println!("{}",serde_json::json!({"class":"SIMULATED","sha256":s.snapshot("local-user",space,label,&data)?}));
        }
        ["snapshot","restore",root,space,label] => {
            use std::io::Write;
            let s=philinux::workspaces::Store::open(root,|b|philinux::vfs::Vfs::from_bytes(b).is_ok())?;
            let (_,data)=s.restore("local-user","local-user",space,label)?;
            io::stdout().lock().write_all(&data)?;
        }
        ["agent","synthetic-fixture"] => {
            use philinux::{agent::{AgentRequest,Auth,RunCheck,Session},contract::{Class,digest_bytes}};
            let token=[9;32];
            let a=Auth{token:&token,origin:"local:philinux"};
            let mut session=Session::new(token,a.origin,"desk")?;
            let d=digest_bytes(b"isolated fixture version 1");
            let request=AgentRequest{schema:1,id:"fixture-once".into(),workspace:"desk".into(),line:"echo fixture".into(),
                required:Class::Simulated,output_budget:128,network:false};
            let p=session.plan(a,&serde_json::to_vec(&request)?,&d,1)?;
            let r=session.execute(RunCheck{auth:a,approved_digest:Some(&p.sha256),revision:&d,tick:2},&p)?;
            println!("{}",serde_json::json!({"fixture_only":true,"plan":p,"receipt":r}));
        }
        ["verify-receipt"] => {
            let mut data=Vec::new();
            io::stdin().take(1_048_577).read_to_end(&mut data)?;
            if data.len()>1_048_576 {return Err("RECEIPT_LIMIT".into());}
            let parsed: c::Envelope<serde_json::Value>=serde_json::from_slice(&data)?;
            if !parsed.verify() {return Err("DIGEST_MISMATCH".into());}
            println!("{}",serde_json::json!({"integrity":"MATCH","authenticity":"NOT_ESTABLISHED","sha256":parsed.sha256}));
        }
        ["terminal-json"] => {
            use std::io::BufRead;
            let mut sim=philinux::simulator::Simulator::default();
            let input=io::stdin();
            let mut reader=input.lock();
            loop {
                let mut bytes=Vec::new();
                let n=(&mut reader).take(16_385).read_until(b'\n',&mut bytes)?;
                if n==0 {break;}
                println!("{}",sim.wire(&bytes));
                if n>16_384 {break;}
            }
        }
        _ => return Err("usage: philinux doctor [--json] | plan | exec (JSON on stdin) | vfs initial | vfs run ARGV (snapshot on stdin)".into()),
    }
    Ok(())
}
