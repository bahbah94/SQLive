use std::process::{Command, Stdio};
use std::io::{BufRead, BufReader, Write};
use std::thread;
use std::time::Duration;
use rusqlite::{params, Connection};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();

    // Parse arguments
    let mut binary_path = String::new();
    let mut functions = Vec::new();
    let mut help = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => help = true,
            "-f" | "--functions" => {
                i += 1;
                if i < args.len() {
                    functions = args[i].split(',').map(|s| s.trim().to_string()).collect();
                }
            }
            arg if !arg.starts_with('-') => {
                binary_path = arg.to_string();
            }
            _ => {}
        }
        i += 1;
    }

    

    if help || binary_path.is_empty() || functions.is_empty() {
        println!("SQLive - Query running programs with SQL");
        println!();
        println!("USAGE:");
        println!("    cargo run -- <binary_path> --functions <function1,function2,...>");
        println!();
        println!("EXAMPLES:");
        println!("    cargo run -- ./webserver --functions handle_users_endpoint");
        println!("    cargo run -- ./webserver --functions 'handle_users_endpoint,handle_data_endpoint,handle_health_endpoint'");
        println!("    cargo run -- ./myapp -f 'process_request,send_response'");
        println!();
        println!("OPTIONS:");
        println!("    -f, --functions <FUNCS>    Comma-separated list of function names to trace");
        println!("    -h, --help                 Print help information");
        println!();
        std::process::exit(1);
    }

    // Create CSV file
    std::fs::File::create("/tmp/sqlive_capture.csv")?;
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open("/tmp/sqlive_capture.csv")?;
    writeln!(file, "timestamp,pid,comm,function,arg0,arg1,arg2")?;

    // Build bpftrace script dynamically based on provided functions
    let mut script = String::new();
    for func in &functions {
        script.push_str(&format!(
            "uprobe:{}:{} {{ printf(\"%lu,%d,%s,%s,%lld,%lld,%lld\\n\", nsecs/1000, pid, comm, \"{}\", arg0, arg1, arg2); }}\n",
            binary_path, func, func
        ));
    }

    println!("╔════════════════════════════════════════════════════════════╗");
    println!("║          SQLive - Live SQL Queries on Programs             ║");
    println!("╚════════════════════════════════════════════════════════════╝");
    println!();
    println!("📌 Target:    {}", binary_path);
    println!("📌 Functions: {}", functions.join(", "));
    println!();

    // Start bpftrace in background thread
    let script_clone = script.clone();
    let binary_clone = binary_path.clone();
    thread::spawn(move || {
        let mut child = Command::new("sudo")
            .arg("bpftrace")
            .arg("-e")
            .arg(&script_clone)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("Failed to spawn bpftrace. Make sure bpftrace is installed and you have sudo access.");

        let stdout = child.stdout.take().unwrap();
        let reader = BufReader::new(stdout);

        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open("/tmp/sqlive_capture.csv")
            .expect("Failed to open CSV");

        for line in reader.lines() {
            if let Ok(line) = line {
                let line = line.trim();
                if !line.is_empty() && !line.contains("Attaching") && !line.contains("probe") {
                    let _ = writeln!(file, "{}", line);
                    let _ = file.flush();
                }
            }
        }
    });

    // Give bpftrace time to start
    //println!("⏳ Initializing bpftrace...");
    thread::sleep(Duration::from_secs(1));
    println!("✓ Ready! Listening for function calls...\n");

    println!("💡 Example queries:");
    println!("   SELECT function, COUNT(*) FROM calls GROUP BY function;");
    println!("   SELECT arg0, COUNT(*) FROM calls GROUP BY arg0;");
    println!("   SELECT * FROM calls LIMIT 10;");
    println!("   SELECT * FROM calls WHERE function = 'handle_users_endpoint';\n");

    // Main thread: query loop
    let stdin = std::io::stdin();
    loop {
        print!("sql> ");
        std::io::stdout().flush()?;

        let mut query = String::new();
        stdin.read_line(&mut query)?;
        let query = query.trim();

        if query == "exit" || query == "quit" {
            println!("👋 Goodbye!");
            break;
        }
        if query.is_empty() {
            continue;
        }

        // Reload CSV into fresh connection each query
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE calls (
                timestamp INTEGER,
                pid INTEGER,
                comm TEXT,
                function TEXT,
                arg0 INTEGER,
                arg1 INTEGER,
                arg2 INTEGER
            )"
        )?;

        let csv_file = std::fs::File::open("/tmp/sqlive_capture.csv")?;
        let csv_reader = BufReader::new(csv_file);
        let mut skip_header = true;

        for line in csv_reader.lines() {
            if let Ok(line) = line {
                if skip_header {
                    skip_header = false;
                    continue;
                }

                let parts: Vec<&str> = line.split(',').collect();
                if parts.len() >= 7 {
                    if let (Ok(ts), Ok(pid), Ok(a0), Ok(a1), Ok(a2)) = (
                        parts[0].parse::<i64>(),
                        parts[1].parse::<i32>(),
                        parts[4].parse::<i64>(),
                        parts[5].parse::<i64>(),
                        parts[6].parse::<i64>(),
                    ) {
                        conn.execute(
                            "INSERT INTO calls VALUES (?,?,?,?,?,?,?)",
                            params![ts, pid, parts[2], parts[3], a0, a1, a2],
                        )?;
                    }
                }
            }
        }

        // Execute query
        match conn.prepare(query) {
            Ok(mut stmt) => {
                let cols = stmt.column_count();
                let names: Vec<_> = (0..cols)
                    .map(|i| stmt.column_name(i).unwrap_or("?").to_string())
                    .collect();
                println!("{}", names.join(" | "));

                match stmt.query_map([], |row| {
                    let mut vals = Vec::new();
                    for i in 0..cols {
                        let v = row.get::<_, i64>(i)
                            .map(|x| x.to_string())
                            .or_else(|_| row.get::<_, String>(i))
                            .unwrap_or_else(|_| "NULL".to_string());
                        vals.push(v);
                    }
                    Ok(vals)
                }) {
                    Ok(rows) => {
                        let mut row_count = 0;
                        for row in rows {
                            if let Ok(v) = row {
                                println!("{}", v.join(" | "));
                                row_count += 1;
                            }
                        }
                        if row_count == 0 {
                            println!("(no results)");
                        }
                    }
                    Err(e) => println!("❌ Error: {}", e),
                }
            }
            Err(e) => println!("❌ Parse error: {}", e),
        }
        println!();
    }

    Ok(())
}