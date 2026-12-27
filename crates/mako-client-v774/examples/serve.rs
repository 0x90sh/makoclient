struct Out;
impl log::Log for Out {
    fn enabled(&self, _: &log::Metadata) -> bool { true }
    fn log(&self, r: &log::Record) {
        if r.level() <= log::Level::Info && !r.target().starts_with("wgpu") { println!("{}", r.args()); }
    }
    fn flush(&self) {}
}
fn main() {
    log::set_logger(&Out).unwrap();
        use mako_integrated_server::v774::{HostConfig, WorldTypeV774};
        log::set_max_level(log::LevelFilter::Info);
        let saves = mako_client_v774::v774_host::saves();
        let _ = saves.create("speed", 5, mako_integrated_server::GameMode::Creative, WorldTypeV774::Generated, 1)
            .map(|(folder, _)| println!("made {folder}"));
        let started = std::time::Instant::now();
        let _host = mako_client_v774::v774_host::open_world("speed", HostConfig::localhost(25577)).unwrap();
        println!("serving after {:?}", started.elapsed());
        std::thread::sleep(std::time::Duration::from_secs(7200));
}
