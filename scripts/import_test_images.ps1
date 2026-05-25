param (
    [string]$SourceDir = "D:\Works\eLine\Elevator\eLine\eLine原图",
    [string]$TargetLibrary = "test_eagle_library.eagle"
)

$targetImagesDir = Join-Path $TargetLibrary "images"
if (-not (Test-Path $targetImagesDir)) {
    New-Item -ItemType Directory -Path $targetImagesDir | Out-Null
}

$files = Get-ChildItem -Path $SourceDir -Recurse -File -Include *.jpg,*.jpeg,*.png,*.webp | Select-Object -First 50
Write-Host "Found $($files.Count) valid images to import from $SourceDir"

foreach ($file in $files) {
    # Generate Eagle-like 16 char ID
    $id = [guid]::NewGuid().ToString("N").Substring(0, 16)
    $ext = $file.Extension.TrimStart('.').ToLower()
    $name = $file.BaseName

    $infoDir = Join-Path $targetImagesDir "$id.info"
    New-Item -ItemType Directory -Path $infoDir | Out-Null

    $targetFile = Join-Path $infoDir "$id.$ext"
    Copy-Item -Path $file.FullName -Destination $targetFile

    $metadata = @{
        id = $id
        name = $name
        ext = $ext
        tags = @("test", "import")
    }

    $json = $metadata | ConvertTo-Json -Compress
    $metadataPath = Join-Path $infoDir "metadata.json"
    
    $utf8NoBom = New-Object System.Text.UTF8Encoding $False
    [System.IO.File]::WriteAllText($metadataPath, $json, $utf8NoBom)
    
    Write-Host "Imported: $name as $id"
}

Write-Host "Import complete!"
