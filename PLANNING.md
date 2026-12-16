# Planificación

Pendiente para Sito Mac Cleaner. Sale de una limpieza real del 2026-11-30: el disco llegó al
100 % (Docker dio errores de E/S y ni `pnpm store prune` pudo correr), y el cleaner no vio buena
parte de lo que se podía borrar. Tamaños medidos ese día en el Mac del autor.

## 1. Cachés: recorrer todo `~/Library/Caches`

Hoy `cli/disk-clean` solo mira 10 subcarpetas fijas (Google, Helium, Spotify, Waterfox, Firefox,
Steam, ms-playwright, dotslash, node-gyp, typescript). De 4.2 GB solo vio ~1.1 GB.

- [x] Recorrer cada subcarpeta de `~/Library/Caches` de más de 50 MB, salvo `com.apple.*`
      (del sistema). La lista fija queda solo para rutas fuera de `Caches` (GoogleUpdater, Code,
      `.gradle/caches`).
- [x] Actualizadores (`*.ShipIt`, `*-updater`): nota "cierra la app antes". Medido:
      `com.microsoft.VSCode.ShipIt` 2.2 GB, `@lineardesktop-updater` 430 MB (descargas de
      actualizaciones ya instaladas).
- [x] Otras que no veía (entran solas si pasan de 50 MB; Homebrew queda en `brew cleanup`): `pip` 72 MB, `Homebrew` 65 MB (mejor `brew cleanup --prune=all`, ver
      paquetes), `pnpm` 43 MB, y las de apps propias (`sito-editor` 87 MB, `sito-file-browser`
      52 MB).

## 2. Rust: `~/.cargo` y `~/.rustup`

- [ ] `~/.cargo` (1.4 GB): borrar `registry/src` (1.1 GB, fuentes descomprimidas; cargo las saca
      otra vez de `registry/cache`) y, aparte, `registry/cache` (161 MB, se vuelven a descargar)
      y `git/checkouts`. Nunca `bin/` (los binarios instalados con `cargo install`).
- [ ] `~/.rustup` (1.3 GB): hoy es solo la toolchain por defecto (`stable-aarch64-apple-darwin`),
      que hace falta. Mostrar el tamaño como información y ofrecer borrar solo las toolchains
      que no sean la de `rustup default` (`rustup toolchain uninstall <nombre>`), más
      `downloads/` y `tmp/` si tienen algo.

## 3. Git worktrees terminados

- [ ] Encontrar worktrees bajo `$PROJECTS` (`git worktree list` de cada repo) cuya rama ya está
      mergeada o cuyo upstream ya no existe, y ofrecer `git worktree remove`. Si no está
      mergeada, ofrecer solo sus `node_modules`. Medido: 5 worktrees `wt-mono-*` del monorepo
      del trabajo, ~10 GB.
- [ ] Nunca un worktree con cambios sin commitear (`git status --porcelain` no vacío).

## 4. Docker: el disco virtual no encoge

- [ ] La sección Docker borra imágenes sin usar y caché de build, pero `Docker.raw` sigue
      ocupando lo mismo (12 GB en `~/Library/Containers/com.docker.docker`). Mostrarlo como
      información con el paso para encogerlo (Docker Desktop → Troubleshoot → Purge data, o
      reducir el límite de disco en Settings → Resources).
- [ ] Avisar antes de que el disco se llene: con menos de ~10 GB libres, Docker puede romper su
      base de datos al construir imágenes.

## 5. Datos grandes de apps (solo información)

En `~/Library/Application Support` había 40 GB. No se borran desde el cleaner (son datos de la
app), pero sí conviene mostrarlos con el paso para limpiarlos desde cada una:

- [ ] Claude Desktop `vm_bundles` (11.2 GB): la máquina virtual para ejecutar código / Cowork.
      Con Claude cerrado se puede borrar; la vuelve a descargar al usarla.
- [ ] VS Code `User/workspaceStorage` (parte de 2 GB): carpetas de proyectos que ya no existen
      (cada una tiene un `workspace.json` con la ruta: borrar las que apuntan a rutas ausentes).
- [ ] Juegos: Steam (8.3 GB), Battle.net (1.7 GB): tamaño y "desinstala desde la app".
- [ ] Chrome (`Google`, 4 GB), Discord, Helium y Firefox (~1–1.5 GB cada uno): caché desde
      la app.
