# This helper runs once per control operation. The live frames bypass PowerShell.
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = New-Object Text.UTF8Encoding($false)
function Get-HueMessage($English, $French) {
    if ($env:LIGHTSHOW_LANG -match '^fr(?:[-_]|$)') { return $French }
    return $English
}
try {
    Add-Type -AssemblyName System.Security
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Net;
using System.Net.Security;
using System.Security.Cryptography.X509Certificates;
using System.Text.RegularExpressions;
public static class HueTls {
    public static readonly List<X509Certificate2> Roots = new List<X509Certificate2>();
    public static string Expected, Authenticated;
    public static void Configure(HttpWebRequest request) {
        request.ServerCertificateValidationCallback = Validate;
        request.AllowAutoRedirect = false;
        request.Proxy = null;
        request.Timeout = 4000;
        request.ReadWriteTimeout = 4000;
    }
    static bool Validate(object sender, X509Certificate cert, X509Chain supplied, SslPolicyErrors errors) {
        if (cert == null) return false;
        var leaf = new X509Certificate2(cert);
        string id = leaf.GetNameInfo(X509NameType.SimpleName, false).ToLowerInvariant();
        if (!Regex.IsMatch(id, @"\A[0-9a-f]{16}\z") || (Expected != null && id != Expected)) return false;
        using (var chain = new X509Chain()) {
            foreach (var ca in Roots) chain.ChainPolicy.ExtraStore.Add(ca);
            if (supplied != null) foreach (var e in supplied.ChainElements) chain.ChainPolicy.ExtraStore.Add(e.Certificate);
            chain.ChainPolicy.RevocationMode = X509RevocationMode.NoCheck;
            chain.ChainPolicy.VerificationFlags = X509VerificationFlags.AllowUnknownCertificateAuthority;
            chain.ChainPolicy.ApplicationPolicy.Add(new System.Security.Cryptography.Oid("1.3.6.1.5.5.7.3.1"));
            if (!chain.Build(leaf) || chain.ChainElements.Count < 2) return false;
            var anchor = chain.ChainElements[chain.ChainElements.Count-1].Certificate;
            // X509Certificate.Equals only compares issuer and serial number.
            string anchorDer = anchor.GetRawCertDataString();
            if (!Roots.Exists(ca => ca.GetRawCertDataString() == anchorDer)) return false;
            Authenticated = id;
            return true;
        }
    }
}
'@
    $dir = Join-Path $env:LOCALAPPDATA 'Lightshow\Hue'
    $caPath = Join-Path $dir 'roots.pem'
    if (![IO.File]::Exists($caPath)) {
        throw (Get-HueMessage 'Install the official Hue root certificates in %LOCALAPPDATA%\Lightshow\Hue\roots.pem to connect to the bridge.' 'Pour connecter le pont, placez les certificats racines officiels Hue dans %LOCALAPPDATA%\Lightshow\Hue\roots.pem.')
    }
    try {
        $pem = [IO.File]::ReadAllText($caPath)
        $pattern = '-----BEGIN CERTIFICATE-----\s*([A-Za-z0-9+/=\s]+?)\s*-----END CERTIFICATE-----'
        $blocks = [regex]::Matches($pem, $pattern)
        if (!$blocks.Count -or [regex]::Replace($pem, $pattern, '').Trim().Length -gt 0) { throw 'Invalid PEM' }
        # Each locally supplied trust anchor must match an official Hue certificate.
        $fingerprints = @(
            'F0BD8E6509E82F774D63BC009D5388C969FE3DCF7D6D541D6351B72B898D8ACF'
            'D8B89448B2AF8E1676185AC07219EE9DCBC8F01C122A026A2A4B7B5CFE0328B8'
        )
        $sha256 = [Security.Cryptography.SHA256]::Create()
        try {
            foreach ($block in $blocks) {
                $der = [Convert]::FromBase64String($block.Groups[1].Value)
                $hash = [BitConverter]::ToString($sha256.ComputeHash($der)).Replace('-', '')
                if ($fingerprints -notcontains $hash) { throw 'Unknown Hue root certificate' }
                $root = New-Object Security.Cryptography.X509Certificates.X509Certificate2(,$der)
                [void][HueTls]::Roots.Add($root)
            }
        } finally { $sha256.Dispose() }
    } catch {
        throw (Get-HueMessage 'Could not validate %LOCALAPPDATA%\Lightshow\Hue\roots.pem. Use only official Hue root certificates in PEM format.' 'Impossible de valider %LOCALAPPDATA%\Lightshow\Hue\roots.pem. Utilisez uniquement les certificats racines officiels Hue au format PEM.')
    }
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $bridge = [Net.IPAddress]::Parse($env:LS_HUE_IP).ToString()
    $path = Join-Path $dir ($bridge + '.dpapi')
    function Request-Hue ($verb, $resource, $body) {
        $req = [Net.HttpWebRequest]::Create("https://$bridge$resource")
        [HueTls]::Configure($req)
        $req.Method = $verb
        if ($auth) { $req.Headers.Add('hue-application-key',$auth.username) }
        if ($body) {
            $req.ContentType = 'application/json'
            $bytes = [Text.Encoding]::UTF8.GetBytes($body)
            $req.ContentLength = $bytes.Length
            $stream = $req.GetRequestStream()
            try { $stream.Write($bytes,0,$bytes.Length) } finally { $stream.Dispose() }
        }
        $response = $req.GetResponse()
        try {
            $limit = 4MB
            $tooLarge = Get-HueMessage 'Hue response too large.' 'Réponse Hue trop volumineuse.'
            if ($response.ContentLength -gt $limit) { throw $tooLarge }
            $stream = $response.GetResponseStream()
            $buffer = New-Object byte[] 8192
            $payload = New-Object IO.MemoryStream
            try {
                $timer = [Diagnostics.Stopwatch]::StartNew()
                while (($count = $stream.Read($buffer, 0, $buffer.Length)) -gt 0) {
                    if ($payload.Length + $count -gt $limit) { throw $tooLarge }
                    if ($timer.Elapsed.TotalSeconds -ge 15) {
                        throw (Get-HueMessage 'Hue response timed out.' 'Délai de réponse Hue dépassé.')
                    }
                    $payload.Write($buffer, 0, $count)
                }
                $payload.Position = 0
                $reader = New-Object IO.StreamReader($payload)
                try { $result = $reader.ReadToEnd() | ConvertFrom-Json } finally { $reader.Dispose() }
            } finally { $payload.Dispose() }
            if ($result.errors.Count) { throw ($result.errors.description -join ', ') }
            return $result
        } finally { $response.Dispose() }
    }
    if ($env:LS_HUE_OP -eq 'pair') {
        $reply = Request-Hue POST '/api' '{"devicetype":"lightshow#windows","generateclientkey":true}'
        if ($reply.error.type -eq 101) { throw (Get-HueMessage 'Press the round button on the Hue Bridge and retry within 30 seconds.' 'Appuyez sur le bouton rond du pont Hue puis réessayez sous 30 secondes.') }
        $auth = $reply.success
        if (!$auth -or $auth.username -notmatch '^[a-zA-Z0-9_-]{8,128}$' -or $auth.clientkey -notmatch '^[0-9a-fA-F]{32}$' -or ![HueTls]::Authenticated) {
            throw (Get-HueMessage 'The bridge rejected pairing.' 'Appairage refusé par le pont.')
        }
        $record = @{ username=$auth.username; clientkey=$auth.clientkey; bridgeid=[HueTls]::Authenticated } | ConvertTo-Json -Compress
        $cipher = [Security.Cryptography.ProtectedData]::Protect([Text.Encoding]::UTF8.GetBytes($record),$null,'CurrentUser')
        [void][IO.Directory]::CreateDirectory($dir)
        $tmp = Join-Path $dir ([guid]::NewGuid().ToString() + '.tmp')
        try {
            [IO.File]::WriteAllBytes($tmp,$cipher)
            if ([IO.File]::Exists($path)) {
                $backup = $tmp + '.old'
                try { [IO.File]::Replace($tmp,$path,$backup) }
                finally { if ([IO.File]::Exists($backup)) { [IO.File]::Delete($backup) } }
            } else { [IO.File]::Move($tmp,$path) }
        } finally { if ([IO.File]::Exists($tmp)) { [IO.File]::Delete($tmp) } }
        exit 0
    }
    $plain = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($path),$null,'CurrentUser')
    $auth = [Text.Encoding]::UTF8.GetString($plain) | ConvertFrom-Json
    [HueTls]::Expected = $auth.bridgeid
    $resource = '/clip/v2/resource/entertainment_configuration'
    if ($env:LS_HUE_OP -eq 'save_area') {
        $edit = $env:LS_HUE_ZONE | ConvertFrom-Json
        $available = @(Request-Hue GET '/clip/v2/resource/light' | ForEach-Object { $_.data })
        $groups = (Request-Hue GET $resource).data
        $groupsPath = '/api/' + $auth.username + '/groups'
        $lights = @(foreach ($device in $edit.members) {
            $matchesForDevice = @($available | Where-Object { $_.owner.rid -eq $device })
            if (!$matchesForDevice.Count) { throw (Get-HueMessage 'Light unavailable.' 'Lampe indisponible.') }
            foreach ($light in $matchesForDevice) {
                if ($light.id_v1 -notmatch '^/lights/(\d+)$') { throw (Get-HueMessage 'Light cannot be assigned.' 'Affectation de la lampe impossible.') }
                $Matches[1]
            }
        })
        if ($lights.Count -lt 1 -or $lights.Count -gt 10) { throw (Get-HueMessage 'Choose 1 to 10 lights.' 'Choisissez 1 à 10 lampes.') }
        $body = @{ lights = $lights }
        if ($edit.area) {
            $area = $groups | Where-Object id -eq $edit.area
            if (!$area -or $area.id_v1 -notmatch '^/groups/(\d+)$' -or $area.status -eq 'active') {
                throw (Get-HueMessage 'Area unavailable or in use.' 'Zone indisponible ou occupée.')
            }
            $path = $groupsPath + '/' + $Matches[1]
            $members = @($available | Where-Object { $area.light_services.rid -contains $_.id } | ForEach-Object { $_.owner.rid } | Sort-Object -Unique)
            if (($members -join ',') -ne (($edit.original | Sort-Object -Unique) -join ',')) {
                throw (Get-HueMessage 'Area changed. Refresh and try again.' 'La zone a changé. Actualisez puis réessayez.')
            }
            $result = Request-Hue PUT $path ($body | ConvertTo-Json -Compress)
            if ($result.error) { throw ($result.error.description -join ', ') }
            [Console]::WriteLine($area.id)
        } else {
            if (@($groups | Where-Object { $_.metadata.name -eq 'Light Show' }).Count) {
                throw (Get-HueMessage 'Light Show already exists. Refresh and select it.' 'Light Show existe déjà. Actualisez puis sélectionnez cette zone.')
            }
            $body.name = 'Light Show'
            $body.type = 'Entertainment'
            $body.class = 'Other'
            $result = Request-Hue POST $groupsPath ($body | ConvertTo-Json -Compress)
            if ($result.error) { throw ($result.error.description -join ', ') }
            $v1 = '/groups/' + $result.success.id
            $created = (Request-Hue GET $resource).data | Where-Object id_v1 -eq $v1
            if (!$created) { throw (Get-HueMessage 'Area created. Refresh its inventory.' 'Zone créée. Actualisez son inventaire.') }
            [Console]::WriteLine($created.id)
        }
        exit 0
    }
    if ($env:LS_HUE_OP -eq 'ambient') {
        $batch = $env:LS_HUE_ZONE | ConvertFrom-Json
        foreach ($light in (Request-Hue GET '/clip/v2/resource/light').data) {
            $item = $batch.PSObject.Properties[$light.owner.rid]
            if (!$item) { continue }
            $rgb = $item.Value
            $level = ($rgb | Measure-Object -Maximum).Maximum
            $body = @{ on = @{ on = $level -gt 0 }; dynamics = @{duration = 800} }
            if ($level -gt 0) {
                if ($light.dimming) { $body.dimming = @{brightness = [Math]::Max(0.1,100 * $level / 255)} }
                if ($light.color) {
                    $r,$g,$b = @($rgb | ForEach-Object {
                        $v = $_ / 255.0
                        if ($v -le 0.04045) { $v / 12.92 } else { [Math]::Pow(($v + 0.055) / 1.055, 2.4) }
                    })
                    $x = 0.664511*$r + 0.154324*$g + 0.162028*$b
                    $y = 0.283881*$r + 0.668433*$g + 0.047685*$b
                    $total = $x + $y + 0.000088*$r + 0.072310*$g + 0.986039*$b
                    $body.color = @{xy = @{x = $x/$total; y = $y/$total}}
                }
            }
            [void](Request-Hue PUT ('/clip/v2/resource/light/' + $light.id) ($body | ConvertTo-Json -Depth 5 -Compress))
            Start-Sleep -Milliseconds 120
        }
        exit 0
    }
    if ($env:LS_HUE_OP -eq 'zones') {
        $zones = (Request-Hue GET $resource).data
        $devices = @{}
        $owners = @{}
        foreach ($d in (Request-Hue GET '/clip/v2/resource/device').data) { $devices[$d.id] = $d.metadata.name }
        $renderers = @{}
        foreach ($s in (Request-Hue GET '/clip/v2/resource/entertainment').data) {
            $id = $s.owner.rid
            if (!$id) { continue }
            $owners[$s.id] = $id
            if ($s.renderer -eq $true) { $renderers[$id] = $true }
        }
        $ambientCapabilities = @{}
        foreach ($light in (Request-Hue GET '/clip/v2/resource/light').data) {
            $id = $light.owner.rid
            if (!$id) { continue }
            if (!$ambientCapabilities.ContainsKey($id)) {
                $ambientCapabilities[$id] = @{ color = $false; dimming = $false }
            }
            if ($light.color) { $ambientCapabilities[$id].color = $true }
            if ($light.dimming) { $ambientCapabilities[$id].dimming = $true }
        }
        foreach ($id in $devices.Keys) {
            $caps = $ambientCapabilities[$id]
            if (!$renderers[$id] -and !$caps) { continue }
            $kind = if ($renderers[$id]) { "L" } else { "A" }
            $label = $devices[$id] -replace '[\t\r\n]', ' '
            [Console]::WriteLine(($kind, $id, $label, [int]$caps.color, [int]$caps.dimming) -join [char]9)
        }
        foreach ($z in $zones) {
            $name = $z.metadata.name
            if (!$name) { $name = $z.name }
            $name = "$name" -replace '[\t\r\n]', ' '
            [Console]::WriteLine(("Z", $z.id, [int]($z.status -eq 'active'), $name) -join [char]9)
            foreach ($c in $z.channels) {
                foreach ($m in $c.members) {
                    $id = $owners[$m.service.rid]
                    if (!$id -or !$devices.ContainsKey($id)) { throw (Get-HueMessage 'A Hue channel has no known device. Refresh the area.' 'Canal Hue sans appareil identifié. Actualisez la zone.') }
                    $label = $devices[$id] -replace '[\t\r\n]', ' '
                    [Console]::WriteLine(("C", $c.channel_id, $id, $label) -join [char]9)
                }
            }
        }
    } else {
        $zone = [guid]::Parse($env:LS_HUE_ZONE).ToString()
        $target = "$resource/$zone"
        if ($env:LS_HUE_OP -eq 'start') {
            if ((Request-Hue GET $target).data.status -eq 'active') { throw (Get-HueMessage 'Area already in use. Stop Hue Sync before starting.' 'Zone déjà utilisée. Arrêtez Hue Sync avant de démarrer.') }
            [void](Request-Hue PUT $target '{"action":"start"}')
            # An anonymous child stdout pipe transfers credentials to the DTLS client.
            [Console]::WriteLine($auth.username)
            [Console]::WriteLine($auth.clientkey)
        } elseif ($env:LS_HUE_OP -eq 'stop') {
            # Never stop a stream that another client acquired after our disconnect.
            $current = (Request-Hue GET $target).data
            if ($current.status -eq 'active') {
                $app = [Net.HttpWebRequest]::Create("https://$bridge/auth/v1")
                [HueTls]::Configure($app)
                $app.Headers.Add('hue-application-key',$auth.username)
                $resp = $app.GetResponse()
                try { $owner = $resp.Headers['hue-application-id'] } finally { $resp.Dispose() }
                if ($owner -and $owner -eq $current.active_streamer.rid) {
                    [void](Request-Hue PUT $target '{"action":"stop"}')
                } elseif (!$owner -or !$current.active_streamer.rid) {
                    throw (Get-HueMessage 'The bridge did not confirm stream ownership. Check the area in Hue.' 'Le pont ne confirme pas le propriétaire du flux. Vérifiez la zone dans Hue.')
                }
            }
        } else { throw (Get-HueMessage 'Unknown Hue operation.' 'Opération Hue inconnue.') }
    }
} catch {
    [Console]::Error.WriteLine($_.Exception.GetBaseException().Message)
    exit 1
}
