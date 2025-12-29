#[derive(Clone, Copy)]
pub struct CommandOptions {
    pub json: bool,
    pub dry_run: bool,
    pub assume_yes: bool,
}
