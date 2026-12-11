<#
.SYNOPSIS
  Registers the optional sparse (external-location) package identity that
  gives the *portable* OpenTaskbar build a package identity, enabling the
  real UserNotificationListener path (notification mirroring parity with
  the Microsoft Store build).

.DESCRIPTION
  This is an explicitly opt-in, per-user registration. It does not change
  how OpenTaskbar is installed, updated (portable updates still come from
  GitHub Releases), or uninstalled. It requires:
    - Windows 10 19041+ (MSIX sparse packages)
    - A code-signing certificate whose Subject exactly matches the
      Publisher in AppxManifest.xml. Create one for local use, e.g.:
        $cert = New-SelfSignedCertificate -Type Custom -Subject `
          "CN=OpenTaskbar Sparse (local)" `
          -KeyUsage DigitalSignature -CertStoreLocation Cert:\CurrentUser\My `
          -TextExtension @("2.5.29.37={text}1.3.6.1.5.5.7.3.3","2.5.29.19={text}")
      and set the manifest Publisher to that subject before registering,
      when using a real build. For the shipped repo state the manifest
      contains a documented placeholder; registration will fail loudly
      until Publisher matches your certificate subject (by design — the
      app must never half-register a mismatched identity).
    - Registration is per user: Add-AppxPackage -Register
      -ExternalLocation <folder containing AppxManifest.xml>
      (the external location may be the folder holding OpenTaskBar.exe,
      or a private subfolder; nothing is copied).

  Unregister:
    Get-AppxPackage Alicanztrk.OpenTaskbar.Sparse | Remove-AppxPackage
  After removal the portable build falls back to shell-alert mirroring;
  no app data is affected (the app's files live outside the package).

.NOTES
  Not wired into installers. Run manually once per user to opt into
  notification-mirroring parity on the portable build.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$ExternalLocation
)

$ErrorActionPreference = 'Stop'

$manifest = Join-Path $ExternalLocation 'AppxManifest.xml'
if (-not (Test-Path -LiteralPath $manifest)) {
    throw "AppxManifest.xml not found in '$ExternalLocation'. Extract packaging/sparse/AppxManifest.xml (and logo assets, if you want tile icons) there first."
}
if ((Get-Content -LiteralPath $manifest -Raw) -match 'REPLACE-WITH-SPARSE-SIGNING-CERTIFICATE-SUBJECT') {
    throw 'Replace the Identity Publisher in AppxManifest.xml with your signing certificate Subject before registering.'
}
if (-not (Test-Path -LiteralPath (Join-Path $ExternalLocation 'OpenTaskBar.exe'))) {
    throw 'OpenTaskBar.exe not found in the external location; sparse registration needs the executable beside the manifest.'
}

Add-AppxPackage -Register $manifest -ExternalLocation $ExternalLocation
Write-Host 'Sparse package identity registered. Restart OpenTaskBar; notification mirroring now uses the native listener.'
