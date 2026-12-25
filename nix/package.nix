{
  lib,
  rustPlatform,
  pkg-config,
  wrapGAppsHook4,
  libinput,
  libgbm,
  libGL,
  libdrm,
  libxkbcommon,
  pixman,
  seatd,
  udev,
  wayland,
  gtk4,
  libadwaita,
  linux-pam,
  libpulseaudio,
  callPackage,
  # The conversion engines of Japanese and Chinese. Without them those languages are not offered.
  withEngines ? true,
}:

let
  # Only what the build reads: a change to the docs does not rebuild.
  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../crates
      ../tools/session
      # Installed with it: the data built in asks for its notices to go along.
      ../NOTICE.md
      ../LICENSE
      # The settings app's icon.
      ../tools/icons/io.github.joonhoekim.SublineSettings.svg
      # The lock-style examples subline-config's tests read.
      ../tools/lock-styles
      # And the keyboard-shape examples, and the sound pack's.
      ../tools/osk-layouts
      ../tools/osk-sounds
      ../tools/osk-skins
      # And the looks subline-look's tests read.
      ../tools/looks
      # Recorded touches the gesture tests replay.
      ../traces
    ];
  };
  engines = callPackage ./ime-data.nix { };
in
rustPlatform.buildRustPackage {
  pname = "subline";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;
  inherit src;

  cargoLock = {
    lockFile = ../Cargo.lock;
    # The Smithay fork's revision in Cargo.lock. When it moves, put lib.fakeHash here, build,
    # and copy the hash nix reports (or: nix flake prefetch "git+https://github.com/joonhoekim/smithay.git?rev=<rev>").
    outputHashes."smithay-0.7.0" = "sha256-AbQzihTvLsXKp1Fr+FW3DPb1QVrWxgnpwQYif8IQEZ0=";
  };

  cargoBuildFlags = [ "-p" "subline" "-p" "subline-settings" "-p" "subline-ime" ];
  # Every crate's but the compositor's (its tests start compositors and D-Bus daemons), the
  # settings app's (GTK) and the device checker's.
  cargoTestFlags = [
    "--workspace"
    "--exclude" "subline"
    "--exclude" "subline-settings"
    "--exclude" "subline-check"
  ];

  # subline-ime's tests with the real engines.
  preCheck = lib.optionalString withEngines ''
    export SUBLINE_IME_DATA=${engines}/share/subline/ime SUBLINE_IME_ALL=1
  '';

  nativeBuildInputs = [
    pkg-config
    wrapGAppsHook4
  ];

  buildInputs = [
    libinput
    libgbm
    libGL
    libdrm
    libxkbcommon
    pixman
    seatd
    udev
    wayland
    gtk4
    libadwaita
  ];

  # Only the settings app is a GTK app; the compositor's children should not inherit GTK's paths.
  dontWrapGApps = true;

  postInstall = ''
    install -Dm755 tools/session/sl $out/bin/sl
    substituteInPlace $out/bin/sl --replace-fail "exec subline " "exec $out/bin/subline "
    install -Dm755 tools/session/subline-session $out/bin/subline-session
    substituteInPlace $out/bin/subline-session --replace-fail "exec subline " "exec $out/bin/subline "
    install -Dm644 tools/session/subline.desktop $out/share/wayland-sessions/subline.desktop
    substituteInPlace $out/share/wayland-sessions/subline.desktop --replace-fail "Exec=subline-session" "Exec=$out/bin/subline-session"
    install -Dm644 tools/session/io.github.joonhoekim.SublineSettings.desktop -t $out/share/applications
    install -Dm644 tools/icons/io.github.joonhoekim.SublineSettings.svg -t $out/share/icons/hicolor/scalable/apps
    install -Dm644 tools/session/subline-portals.conf -t $out/share/xdg-desktop-portal
    install -Dm644 tools/session/subline.portal -t $out/share/xdg-desktop-portal/portals
    install -Dm644 tools/session/subline-session.target -t $out/lib/systemd/user
    install -Dm644 tools/session/71-subline-touchpad.rules -t $out/lib/udev/rules.d
    install -Dm644 LICENSE NOTICE.md -t $out/share/doc/subline
    install -Dm644 crates/{{hanja,languages}/data,osk-layout/languages}/LICENSE-*.txt -t $out/share/doc/subline
  ''
  + lib.optionalString withEngines ''
    mkdir -p $out/share/subline
    ln -s ${engines}/share/subline/ime $out/share/subline/ime
    install -Dm644 crates/ime/licenses/* -t $out/share/doc/subline/engines
  '';

  # EGL, xkbcommon, libpam (the lock screen) and libpulse-simple (key sounds) are opened at run time.
  postFixup = ''
    patchelf --add-rpath ${lib.makeLibraryPath [ libGL wayland libxkbcommon linux-pam libpulseaudio ]} $out/bin/subline
    wrapGApp $out/bin/subline-settings
  '';

  passthru.providedSessions = [ "subline" ];

  meta = {
    description = "An opinionated, touch-first Wayland desktop: compositor, window manager and shell in one, and its settings app";
    homepage = "https://github.com/joonhoekim/subline";
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.linux;
    mainProgram = "subline";
  };
}
