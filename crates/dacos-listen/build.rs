//! The innermost loops are in C: only a C compiler may put a multiplication
//! and an addition into one instruction, which the player's processor has.
fn main() {
    println!("cargo:rerun-if-changed=src/loops.c");
    cc::Build::new()
        .file("src/loops.c")
        .opt_level(3)
        .flag_if_supported("-ffp-contract=fast")
        .flag_if_supported("-fno-math-errno")
        .compile("dacos_listen_loops");
}
