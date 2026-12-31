// The platform keyring is the only persistent store for passwords.
use keyring::{Entry, Error};

pub enum Operation {
    Read,
    Write(String),
    Delete,
}

pub async fn run(id: String, op: Operation) -> Result<String, &'static str> {
    adw::gtk::gio::spawn_blocking(move || -> Result<String, Error> {
        let entry = Entry::new(crate::APP_ID, &id)?;
        match op {
            Operation::Read => return entry.get_password(),
            Operation::Write(password) => entry.set_password(&password)?,
            Operation::Delete => match entry.delete_credential() {
                Ok(()) | Err(Error::NoEntry) => (),
                Err(e) => return Err(e),
            },
        }
        Ok(String::new())
    })
    .await
    .ok()
    .and_then(Result::ok)
    .ok_or("No se pudo acceder al llavero. Comprueba que esté desbloqueado.")
}

#[test]
#[ignore = "requires an unlocked test keyring"]
fn keyring_roundtrip() {
    if std::env::var_os("PILOT_TEST_KEYRING").is_none() {
        return;
    }
    adw::glib::MainContext::new().block_on(async {
        let id = format!("test-{}", adw::glib::uuid_string_random());
        run(id.clone(), Operation::Write("temporary-test-value".into()))
            .await
            .unwrap();
        let value = run(id.clone(), Operation::Read).await;
        run(id.clone(), Operation::Delete).await.unwrap();
        assert_eq!(value.unwrap(), "temporary-test-value");
        assert!(run(id, Operation::Read).await.is_err());
    })
}
