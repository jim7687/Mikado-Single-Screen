# translations

Put each Shin Megami Tensei IV translation here in a folder of its own, in Luma3DS's layout (`romfs\` and, when it has
one, `code.ips`, as in `luma\titles\00040000000E5C00`, at any depth). The launcher's **Translations** tab lists the
folders, picks the translation and prepares it for the port:

- its `code.ips` (made for the game without the update, v1.0.0) is moved onto the v1.2.0 update's code, which the port
  runs;
- the translated textures are redrawn over the HD pack; the fonts, letter by letter;
- which of the game's own textures each one is in place of is written down, as the single screen knows screens by them;
- the Xbox / PlayStation icons are remade over them.

What the port makes goes in `<translation>\port\` and never goes into the repository: it derives from the game.

**Shin Megami Tensei IV PT-BR v1.0** by **Equipe Amala** isn't included here, because it is made of the game's own
messages, textures and movies. The installer downloads it into this folder, from the original Mikado, when you pick an
option with the translation. The team's credits are in its `Leia isso.txt` and in [`../CREDITS.md`](../CREDITS.md).

---

**Português:** ponha aqui cada tradução numa pasta própria, no formato do Luma3DS (`romfs\` e, se tiver, `code.ips`).
A aba **Traduções** do launcher a escolhe e prepara para o port (em `<tradução>\port\`). A tradução PT-BR v1.0 da
**Equipe Amala** não vem incluída: o instalador a baixa do Mikado original quando a opção escolhida a usa.
