use estudy_backend::bootstrap;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    bootstrap::run(&args)
}
