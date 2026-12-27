# The libraries are compiled in, from the bundled vendor archive. No downloads.
%global debug_package %{nil}
# No separate debug package is made, so no debug information is needed either.
%global rustflags_debuginfo 0
%global rustflags_codegen_units 16
%global app_id local.Santool

Name:           Santool
Version:        1.3.0
Release:        1%{?dist}
Summary:        Offline developer toolbox
License:        LicenseRef-Santool AND MIT AND Apache-2.0 AND BSD-2-Clause AND BSD-3-Clause AND ISC AND Unicode-3.0 AND Unlicense AND Zlib AND (MIT OR Apache-2.0) AND (Apache-2.0 OR BSD-3-Clause) AND (Apache-2.0 OR BSL-1.0) AND (0BSD OR MIT OR Apache-2.0) AND (Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT) AND (MIT OR Zlib OR Apache-2.0) AND (Unlicense OR MIT)
Source0:        santool-%{version}.tar.gz
Source1:        santool-%{version}-vendor.tar.zst

BuildRequires:  cargo-rpm-macros >= 26
BuildRequires:  desktop-file-utils
BuildRequires:  glib2-devel
BuildRequires:  gtk4-devel >= 4.14
BuildRequires:  libadwaita-devel >= 1.5
BuildRequires:  gtksourceview5-devel
BuildRequires:  python3
BuildRequires:  coreutils
Requires:       hicolor-icon-theme
Recommends:     adwaita-mono-fonts
# Reads text on the screen, in English and Nepali.
Recommends:     tesseract-libs
Recommends:     tesseract-langpack-eng
Recommends:     tesseract-langpack-nep
Provides:       santool = %{version}-%{release}
ExclusiveArch:  x86_64 aarch64

%description
Santool is a set of everyday developer tools in one window: formatters,
converters, encoders, generators, a regex tester, text comparison, a Markdown
preview, Nepali dates and land area, and more. Everything runs on your own
computer. At startup the program asks the kernel to refuse it all network
access, and it never saves what is entered into it.

%prep
%autosetup -n santool-%{version} -a1
%cargo_prep -v vendor

%build
%cargo_build
python3 packaging/licenses.py > THIRD-PARTY-LICENSES.txt

%install
install -Dpm0755 -s target/rpm/santool %{buildroot}%{_bindir}/santool
install -Dpm0755 -s target/rpm/santool-screen %{buildroot}%{_libexecdir}/santool-screen
install -Dpm0644 data/%{app_id}.desktop %{buildroot}%{_datadir}/applications/%{app_id}.desktop
install -Dpm0644 data/%{app_id}.Viewer.desktop %{buildroot}%{_datadir}/applications/%{app_id}.Viewer.desktop
install -Dpm0644 data/%{app_id}.Color.desktop %{buildroot}%{_datadir}/applications/%{app_id}.Color.desktop
install -Dpm0644 data/%{app_id}.Extract.desktop %{buildroot}%{_datadir}/applications/%{app_id}.Extract.desktop
install -Dpm0644 data/%{app_id}.Screen.desktop %{buildroot}%{_datadir}/applications/%{app_id}.Screen.desktop
install -Dpm0644 data/icons/scalable/apps/%{app_id}.svg %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
install -Dpm0644 data/%{app_id}.png %{buildroot}%{_datadir}/icons/hicolor/128x128/apps/%{app_id}.png
install -Dpm0644 packaging/santool.1 %{buildroot}%{_mandir}/man1/santool.1

%check
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.Viewer.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.Color.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.Extract.desktop
desktop-file-validate %{buildroot}%{_datadir}/applications/%{app_id}.Screen.desktop
# The examples are development aids and are left out.
%cargo_test -- --lib --bins --tests

%files
%license LICENSE THIRD-PARTY-LICENSES.txt
%doc README.md
%{_bindir}/santool
%{_libexecdir}/santool-screen
%{_datadir}/applications/%{app_id}.desktop
%{_datadir}/applications/%{app_id}.Viewer.desktop
%{_datadir}/applications/%{app_id}.Color.desktop
%{_datadir}/applications/%{app_id}.Extract.desktop
%{_datadir}/applications/%{app_id}.Screen.desktop
%{_datadir}/icons/hicolor/scalable/apps/%{app_id}.svg
%{_datadir}/icons/hicolor/128x128/apps/%{app_id}.png
%{_mandir}/man1/santool.1*

%changelog
* Sun Dec 27 2026 Santool <santool@localhost> - 1.3.0-1
- See CHANGELOG.md

* Sat Dec 26 2026 Santool <santool@localhost> - 1.2.0-1
- See CHANGELOG.md

* Thu Dec 24 2026 Santool <santool@localhost> - 1.1.0-1
- See CHANGELOG.md

* Thu Dec 24 2026 Santool <santool@localhost> - 1.0.0-2
- New logo and matching colours

* Thu Dec 24 2026 Santool <santool@localhost> - 1.0.0-1
- First version
