# A NixOS machine in QEMU to use a working tree's subline in, as its login session: tools/vm.sh
# builds and starts it. The compositor and the settings app are cargo's builds, copied to the
# shared directory /srv/subline, so a change to them needs no new machine.
{ self }:
{
  lib,
  pkgs,
  modulesPath,
  ...
}:

let
  engines = pkgs.callPackage ./ime-data.nix { };
  # What nix/package.nix installs next to the programs, and the programs of /srv/subline.
  session = pkgs.runCommandLocal "subline-vm-session" {
    src = lib.fileset.toSource {
      root = ../tools;
      fileset = lib.fileset.unions [
        ../tools/session
        ../tools/icons/io.github.joonhoekim.SublineSettings.svg
      ];
    };
    passthru.providedSessions = [ "subline" ];
    meta.mainProgram = "subline";
  } ''
    mkdir -p $out/bin
    for bin in subline subline-settings subline-ime; do
      printf '#!/bin/sh\nexec /srv/subline/bin/%s "$@"\n' $bin > $out/bin/$bin
    done
    substitute $src/session/subline-session $out/bin/subline-session \
      --replace-fail "exec subline " "exec env SUBLINE_IME_DATA=${engines}/share/subline/ime /srv/subline/bin/subline "
    chmod 755 $out/bin/*
    install -Dm644 $src/session/subline.desktop -t $out/share/wayland-sessions
    substituteInPlace $out/share/wayland-sessions/subline.desktop --replace-fail "Exec=subline-session" "Exec=$out/bin/subline-session"
    install -Dm644 $src/session/io.github.joonhoekim.SublineSettings.desktop -t $out/share/applications
    install -Dm644 $src/icons/io.github.joonhoekim.SublineSettings.svg -t $out/share/icons/hicolor/scalable/apps
    install -Dm644 $src/session/subline-portals.conf -t $out/share/xdg-desktop-portal
    install -Dm644 $src/session/subline.portal -t $out/share/xdg-desktop-portal/portals
    install -Dm644 $src/session/subline-session.target -t $out/lib/systemd/user
    install -Dm644 $src/session/71-subline-touchpad.rules -t $out/lib/udev/rules.d
  '';
in
{
  imports = [
    "${modulesPath}/virtualisation/qemu-vm.nix"
    self.nixosModules.default
  ];

  networking.hostName = "subline-vm";
  system.stateVersion = "26.05";
  # The DRM check needs vkms with configfs.
  boot.kernelPackages = pkgs.linuxPackages_latest;

  virtualisation = {
    memorySize = 4096;
    cores = 6;
    diskSize = 8192;
    # tools/vm.sh gives the display, the GPU and the input devices.
    graphics = true;
    sharedDirectories.subline = {
      source = "$SUBLINE_VM_SHARE";
      target = "/srv/subline";
      writable = true;
    };
    # The tree at its own path: the tests have the paths of what they start built in.
    sharedDirectories.tree = {
      source = "$SUBLINE_VM_TREE";
      target = "/srv/tree";
    };
  };

  programs.subline = {
    enable = true;
    package = session;
    greeter = true;
  };
  # Straight into the session; logging out shows the login screen.
  services.greetd.settings.initial_session = {
    command = "${session}/bin/subline-session";
    user = "dev";
  };

  users.users.dev = {
    isNormalUser = true;
    uid = 1000;
    password = "dev";
    extraGroups = [ "wheel" ];
  };
  security.sudo.wheelNeedsPassword = false;

  # Reached from this computer alone (tools/vm.sh forwards a port of 127.0.0.1 to it), with the key
  # it made.
  services.openssh = {
    enable = true;
    settings.PasswordAuthentication = false;
    authorizedKeysFiles = lib.mkForce [ "/srv/subline/key.pub" ];
    # The key's directory is another machine's.
    settings.StrictModes = false;
  };

  hardware.graphics.enable = true;
  services.pipewire = {
    enable = true;
    pulse.enable = true;
  };
  time.timeZone = "Asia/Seoul";
  fonts.packages = with pkgs; [
    inter
    noto-fonts
    noto-fonts-cjk-sans
    noto-fonts-color-emoji
  ];
  environment.systemPackages = with pkgs; [
    adwaita-icon-theme
    dbus
    foot
    gnome-text-editor
    grim
    zenity
  ];
  # The host's own apps, where it is NixOS: its store is this machine's too.
  environment.extraInit = ''
    for host in /srv/subline/host/*; do
      [ -d "$host/bin" ] || continue
      export PATH="$PATH:$host/bin" XDG_DATA_DIRS="$XDG_DATA_DIRS:$host/share"
    done
  '';
}
