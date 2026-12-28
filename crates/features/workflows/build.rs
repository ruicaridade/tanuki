fn main() {
    println!("cargo::rerun-if-changed=migrations");
    println!("cargo::rerun-if-changed=prompts");
    println!("cargo::rerun-if-changed=skills");
}
