# KVM Pilot

Cliente independiente de escritorio para GL.iNet KVM en Ubuntu. Rust, GTK 4, libadwaita, Tokio y WebKitGTK. Sin afiliación con GL.iNet. Licencia MIT.

## Instalación en Ubuntu 26.04

Con Rust estable (probado con 1.91.1) y Cargo disponibles, ejecuta desde el repositorio:

```sh
sudo apt install build-essential pkg-config libssl-dev libadwaita-1-dev libwebkitgtk-6.0-dev gstreamer1.0-plugins-bad gstreamer1.0-nice
./install.sh
```

El instalador escribe el ejecutable en ~/.local/bin y el acceso de escritorio en ~/.local/share/applications. El acceso usa Cairo para reducir la memoria del selector. Ejecuta directamente el binario para usar el renderizador predeterminado de GTK. El visor se crea al conectar.

Autoriza tus VPN y crea **~/.config/kvm-pilot/hosts.toml** con las IPv4 del KVM. Sustituye estos ejemplos y elimina las rutas que no uses.

```toml
NetBird = "192.0.2.1"
Tailscale = "192.0.2.2"
ZeroTier = "192.0.2.3"
```

Si tienes la versión Python se importa hosts.json una vez y se conserva choice.json. No incluyas estos archivos en el repositorio.

## Uso

- Selecciona una VPN para intentar iniciar su servicio systemd y comprobar la portada del KVM. La aplicación no instala VPN ni administra cuentas. Las rutas IP dependen del sistema operativo.
- **Automática** compara en paralelo las rutas disponibles. Prioriza el número de éxitos y después la mediana de hasta tres peticiones HTTPS. Un primer timeout descarta la ruta en esa ronda.
- **Recordar mi elección** guarda el modo al encontrar el KVM. **Cambiar conexión** permite cambiar de ruta, volver al inicio u olvidar la preferencia.
- **Usar Chromium** guarda la preferencia del visor por separado en ~/.config/kvm-pilot/chromium. Actívala si WebKit no expone WebRTC. El navegador externo gestiona su propia sesión y las ventanas abiertas anteriormente no se cierran.
- **F11** alterna la pantalla completa. El botón **Chromium** abre una ventana externa si la versión local de WebKitGTK no admite el vídeo, WebRTC o los controles necesarios. Se requiere Chromium o Google Chrome para esta opción.
- Durante la sesión integrada se mide la portada cada diez segundos. Tras un fallo se intenta recuperar la ruta en la ronda siguiente. En modo automático se vuelven a comparar las rutas. Recuperar la página puede requerir autenticarse otra vez. El monitor no detecta un vídeo congelado si la web responde y no controla las ventanas externas.
- **Solo medir** permite consultar tiempos sin iniciar sesión. **IA local** envía solo las series de tiempos y recuentos a Ollama en 127.0.0.1:11434 mediante curl. Es opcional y requiere el modelo qwen2.5:3b. No analiza imágenes ni realiza acciones.

## Seguridad

Las sondas leen hasta 8 KiB de la portada sin cookies ni credenciales y sin validar el certificado. El título GLKVM permite detectar el servicio pero no demuestra su identidad. El visor usa una sesión efímera independiente. Ante un error TLS, contrasta la huella SHA-256 con una referencia de confianza antes de aceptar el certificado para ese host durante la sesión. Las excepciones no se guardan al cerrar el visor.

## Verificación

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --locked
cargo test --locked -- --ignored  # requiere escritorio gráfico
cargo run --release -- --check
```

La última orden usa las rutas configuradas y devuelve 0 si al menos una responde, 1 si ninguna responde y 2 ante un error de configuración. No comprueba una sesión de vídeo autenticada.
