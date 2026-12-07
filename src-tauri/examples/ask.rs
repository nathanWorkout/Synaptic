//! Teste le cerveau sans micro : `cargo run --example ask -- [openai|gemini] "phrase 1" "phrase 2" ...`
//! Les phrases sont envoyées à la suite, comme une conversation.
use std::sync::atomic::Ordering;
use Synaptic_lib::llm;

fn main() {
    dotenvy::dotenv().ok();
    let mut args = std::env::args().skip(1);
    let provider = args.next().unwrap_or_else(|| "openai".into());
    llm::USE_OPENAI.store(provider == "openai", Ordering::Relaxed);
    for phrase in args {
        println!("\n>>> {phrase}");
        let t = std::time::Instant::now();
        match llm::ask(&phrase) {
            Ok(r) => println!("<<< {r}   ({:.1}s)", t.elapsed().as_secs_f32()),
            Err(e) => println!("!!! {e}"),
        }
    }
}
