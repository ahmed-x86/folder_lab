# Used by .github/workflows/release.yml. The files come from `make install`
# (staged in %{stagedir}), so the RPM has the same layout as every other package.
#
#   rpmbuild -bb --define "_topdir $PWD/rpmbuild" \
#            --define "pkgversion 0.2.0" --define "stagedir $PWD/stage" \
#            packaging/rpm/folder-lab.spec
%global debug_package %{nil}
%global app_id io.github.ahmed_x86.folder_lab

Name:           folder-lab
Version:        %{pkgversion}
Release:        1%{?dist}
Summary:        File manager for Linux
License:        GPL-3.0-only
URL:            https://github.com/ahmed-x86/folder_lab
Requires:       hicolor-icon-theme
Requires:       shared-mime-info
Requires:       fontconfig
Requires:       freetype
Requires:       expat
Requires:       libpng
Requires:       zlib
Requires:       bzip2-libs
Requires:       brotli

%description
Folder Lab is a Linux desktop file manager written in Rust with Slint.
It browses drives, folders, the XDG Trash and recent files, opens items with
their default application and integrates with the desktop through
freedesktop.org D-Bus interfaces. It registers itself in the application menu
and in the "Open With" list of other file managers.

%prep

%build

%install
cp -a %{stagedir}/. %{buildroot}/

%files
%license %{_datadir}/licenses/folder-lab/LICENSE
%doc %{_datadir}/doc/folder-lab/README.md
%{_bindir}/folder-lab
%{_datadir}/applications/%{app_id}.desktop
%{_datadir}/metainfo/%{app_id}.metainfo.xml
%{_datadir}/icons/hicolor/*/apps/%{app_id}.*
%{_mandir}/man1/folder-lab.1*
%dir %{_datadir}/licenses/folder-lab
%dir %{_datadir}/doc/folder-lab
