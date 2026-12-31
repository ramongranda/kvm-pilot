// Runs in an isolated WebKit world. Never submit the form or touch a second factor.
if (window !== top || location.origin !== expected) return false;
for (let i = 0; i < 20; i++) {
    const fields = [...document.querySelectorAll('input[type=password]')].filter(e => e.getClientRects().length);
    if (fields.length) {
        const [field] = fields;
        const hints = [field.name, field.id, field.autocomplete, field.placeholder,
            field.inputMode, field.getAttribute("aria-label"), ...Array.from(field.labels || [], l => l.textContent)].join(" ");
        if (!/password|passwd|contraseña|passwort|密码|senha|mot de passe|пароль/i.test(hints)) return false;
        if (fields.length !== 1 || field.value || field.disabled || field.readOnly ||
            /otp|totp|2fa|one.time|new.password|verification|confirm|code|pin|código|验证码/i.test(hints) ||
            field.inputMode === "numeric" || (field.maxLength > 0 && field.maxLength <= 8) ||
            (field.form && new URL(field.form.action, location.href).origin !== expected)) return false;
        field.value = password;
        field.dispatchEvent(new Event('input', { bubbles: true }));
        field.dispatchEvent(new Event('change', { bubbles: true }));
        return true;
    }
    await new Promise(resolve => setTimeout(resolve, 150));
}
return false;
