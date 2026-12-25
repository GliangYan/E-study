fn main() {
    // sqlx::migrate! embeds new migration files in the binary.
    println!("cargo:rerun-if-changed=migrations");
}
