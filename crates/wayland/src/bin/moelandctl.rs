fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" {
        println!(
            "moelandctl status | commands | parameters | outputs | output NAME
           list [QUERY] | refresh | load MODEL | reload
           play ID [PRIORITY] | stop KIND | set ID VALUE | reset ID
           interaction SETTING VALUE | bind REACTION ID|default
           pipewire on|off | place X Y ZOOM_STEPS
           pause | resume | hide | show | lock | unlock | restore | quit"
        );
        return Ok(());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&moeland::ipc::request(&args)?)?
    );
    Ok(())
}
