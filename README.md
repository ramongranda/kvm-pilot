# KVM Pilot

Lanzador independiente para GL.iNet KVM en Ubuntu con GTK 4 y Chromium. Permite elegir NetBird, Tailscale, ZeroTier o una ruta automática. No está afiliado a GL.iNet.

## Inicio

Instala Python 3, python3-gi, gir1.2-gtk-4.0 y Chromium o Google Chrome. Configura tus VPN y autoriza el equipo antes de usarlo. Crea ~/.config/kvm-pilot/hosts.json con las IPv4 del KVM en cada red. Sustituye las direcciones de ejemplo y elimina las redes que no uses.

```json
{
  "NetBird": "192.0.2.1",
  "Tailscale": "192.0.2.2",
  "ZeroTier": "192.0.2.3"
}
```

Ejecuta `python3 pilot.py`. Marca **Recordar mi elección** antes de conectar para repetir la selección al iniciar. **Cambiar conexión** permite abrir otra ruta u olvidar la preferencia. La ventana anterior de Chromium permanece abierta.

Al elegir una VPN, el lanzador intenta iniciar su servicio systemd si está parado. Automática compara en paralelo las rutas disponibles, priorizando el número de respuestas correctas en tres intentos y después la mediana HTTPS. No cambia la configuración de red ni instala VPN. La ruta real depende del sistema operativo.

La comprobación lee la portada sin credenciales y busca el título GLKVM sin validar el certificado. No autentica el equipo. Chromium mantiene sus controles TLS. Verifica la identidad del dispositivo antes de iniciar sesión. No se almacenan contraseñas en el lanzador.

## Diagnóstico opcional

Tras medir, **IA local** consulta Ollama en 127.0.0.1:11434 con el modelo qwen2.5:3b. Solo envía recuentos y tiempos, sin IP ni capturas. Requiere Ollama y `ollama pull qwen2.5:3b`. Funciona sin IA para todas las conexiones.

Pruebas con `python3 -m unittest`. Licencia MIT.
