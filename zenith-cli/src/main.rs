fn main() -> std::process::ExitCode {
    zenith_axp::run_keeper_helper_if_requested();
    zenith_cli::run()
}
