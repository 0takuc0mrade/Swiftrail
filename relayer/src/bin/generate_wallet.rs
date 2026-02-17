use alloy::signers::local::PrivateKeySigner;
use anyhow::{Context, Result};
use std::fs;
use std::io::{self, Write};
use std::path::Path;

fn main() -> Result<()> {
    println!("== Relayer Wallet Generator ==");

    // Ensure secrets dir exists
    let secrets_dir = Path::new("secrets");
    if !secrets_dir.exists() {
        fs::create_dir(secrets_dir).context("Failed to create secrets directory")?;
    }

    let key_file = secrets_dir.join("keystore.json");
    if key_file.exists() {
        println!("Warning: Key file already exists at {:?}", key_file);
        print!("Overwrite? (y/N): ");
        io::stdout().flush()?;
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        if !input.trim().eq_ignore_ascii_case("y") {
            println!("Aborted.");
            return Ok(());
        }
    }

    // Generate random wallet
    let signer = PrivateKeySigner::random();
    let address = signer.address();
    println!("Generated new wallet address: {}", address);

    // Prompt for password
    println!("Please set a password for this keystore:");
    let password = rpassword::read_password().context("Failed to read password")?;

    println!("Confirm password:");
    let password_confirm = rpassword::read_password().context("Failed to read password")?;

    if password != password_confirm {
        anyhow::bail!("Passwords do not match!");
    }

    // Encrypt and save
    // Use standard dir for temporary storage during creation if needed, but encrypt_keystore takes a dir.
    // We'll generate it directly into secrets.
    // Note: encrypt_keystore generates a filename based on UUID/Address. We might want to rename it or just use it.
    // Actually `encrypt_keystore` returns the path.

    let (_, uuid) = PrivateKeySigner::encrypt_keystore(
        &secrets_dir,
        &mut rand::thread_rng(),
        signer.to_bytes(),
        password,
        None,
    )
    .context("Failed to encrypt keystore")?;
    let path = secrets_dir.join(uuid);

    println!("Keystore saved to: {:?}", path);
    println!("IMPORTANT: Backup this file and remember your password!");

    // Rename to fixed name for easier config? Or just specific path.
    // The user requirement said "./secrets/keystore.json".
    // `encrypt_keystore` creates a file like `UTC--...`. We can rename it.

    fs::rename(path, &key_file).context("Failed to rename keystore file")?;
    println!("Renamed keystore to: {:?}", key_file);

    Ok(())
}
