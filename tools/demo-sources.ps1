param([string]$DemoPath, [string]$CliPath, [switch]$PrepareOnly, [switch]$CheckOnly)
$ErrorActionPreference = 'Stop'
$repo = [IO.Path]::GetFullPath((Split-Path $PSScriptRoot -Parent)).TrimEnd('\')
$base = Join-Path $repo '.local\g3'
$utf8 = New-Object Text.UTF8Encoding($false)
$oldOut = [Console]::OutputEncoding; $oldIn = [Console]::InputEncoding
[Console]::OutputEncoding = $utf8; [Console]::InputEncoding = $utf8

function Assert-PlainPath([string]$Path) {
    $item = [IO.DirectoryInfo]([IO.Path]::GetFullPath($Path))
    while ($null -ne $item) {
        $found = $null
        try { $found = Get-Item -LiteralPath $item.FullName -Force -ErrorAction Stop }
        catch [System.Management.Automation.ItemNotFoundException] { }
        if ($found -and ($found.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw "Reparse point: $($item.FullName)" }
        $item = $item.Parent
    }
}
function Guard {
    foreach ($p in @($repo, (Join-Path $repo '.local'), $base, $DemoPath, (Join-Path $DemoPath 'source-a'), (Join-Path $DemoPath 'source-b'), (Join-Path $DemoPath 'hidden-a'), (Join-Path $DemoPath 'holding'), (Join-Path $DemoPath 'library'))) { Assert-PlainPath $p }
}
function Invoke-Cli([string[]]$Arguments, [switch]$AllowPartial) {
    Guard
    $raw = & $script:exe @Arguments --json
    $code = $LASTEXITCODE
    if ($code -ne 0 -and !($AllowPartial -and $code -eq 10)) { throw "CLI $($Arguments -join ' ') завершилась с кодом $code`: $($raw -join "`n")" }
    try { $result = ($raw -join "`n") | ConvertFrom-Json } catch { throw "CLI вернула некорректный JSON: $($raw -join "`n")" }
    if ($AllowPartial -and $code -eq 10) { Write-Host "Частичная ошибка update: $($raw -join ' ')" -ForegroundColor Yellow }
    return $result
}
function Update([switch]$Offline) { Invoke-Cli @('update', $script:library) -AllowPartial:$Offline }
function Info($id) { Invoke-Cli @('item','info',$script:library,$id) }
function Local-Path([string]$path) {
    if ($path.StartsWith('\\?\')) { return $path.Substring(4) }
    return $path
}
function Show-Item($id) { Info $id | ConvertTo-Json -Depth 10 | Write-Host }
function Assert-TrashFixture {
    Guard
    if (!$script:state.trash) { throw 'В этой старой демонстрации нет отдельного fixture корзины. Подготовьте новую.' }
    $target = [IO.Path]::GetFullPath((Join-Path $script:b 'trash-fixture.gif'))
    $backup = [IO.Path]::GetFullPath((Join-Path $DemoPath 'holding/trash-backup.gif'))
    if (!$target.StartsWith($DemoPath + '\', [StringComparison]::OrdinalIgnoreCase) -or !$backup.StartsWith($DemoPath + '\', [StringComparison]::OrdinalIgnoreCase)) { throw 'Fixture вне демонстрационной папки.' }
    Assert-PlainPath $target; Assert-PlainPath $backup
    if (!(Test-Path -LiteralPath $target -PathType Leaf) -or !(Test-Path -LiteralPath $backup -PathType Leaf)) { throw 'Нет fixture или его резервной копии.' }
    $item = Info $script:state.trash
    $actual = Local-Path ([string]$item.external_path)
    if ($item.id -ne $script:state.trash -or $item.state -ne 'available' -or $item.own_path -or $actual -ine $target -or @($item.alternate_paths).Count -ne 0) { throw 'Карточка не указывает исключительно на специальный fixture.' }
    $expectedHash = (Get-FileHash -LiteralPath $backup -Algorithm SHA256).Hash
    if ((Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -ne $expectedHash -or $item.fingerprint -ine $expectedHash) { throw 'Содержимое fixture или карточки отличается от резервной копии.' }
    return $target
}
function Move-Safe($from, $to) {
    Guard; Assert-PlainPath $from; Assert-PlainPath $to
    if (!(Test-Path -LiteralPath $from)) { throw "Нет пути: $from" }
    if (Test-Path -LiteralPath $to) { throw "Путь уже существует: $to" }
    Move-Item -LiteralPath $from -Destination $to
}
function Show-All {
    Write-Host "Папка: $DemoPath`nБиблиотека: $script:library`nИсточники: $script:a ; $script:b"
    Write-Host 'Источники:'; Invoke-Cli @('source','list',$script:library) | ConvertTo-Json -Depth 10 | Write-Host
    foreach ($id in @($script:state.duplicate, $script:state.single, $script:state.trash) | Where-Object { $_ }) { Show-Item $id }
    Write-Host 'Уведомления:'; @(Invoke-Cli @('notification','list',$script:library)) | ConvertTo-Json -Depth 10 | Write-Host
    Write-Host "Разметка: тег $($script:state.tag) = G3; коллекция $($script:state.collection) = Проверка."
}

try {
    if ($PrepareOnly -and $CheckOnly) { throw 'Выберите только один режим.' }
    Assert-PlainPath $repo; Assert-PlainPath (Join-Path $repo '.local'); Assert-PlainPath $base
    if (!$DemoPath) {
        if (!$CliPath) { $CliPath = Join-Path $repo 'target\debug\refshelf.exe' }
        if (!(Test-Path -LiteralPath $CliPath -PathType Leaf)) { throw "CLI не найден: $CliPath" }
        New-Item -ItemType Directory -Path $base -Force | Out-Null
        $DemoPath = Join-Path $base ('sources-' + [guid]::NewGuid().ToString('N'))
        Guard
        if (Test-Path -LiteralPath $DemoPath) { throw 'Каталог демонстрации уже существует.' }
        New-Item -ItemType Directory -Path $DemoPath -ErrorAction Stop | Out-Null
        $script:exe = Join-Path $DemoPath 'refshelf.exe'; $script:library = Join-Path $DemoPath 'library'
        $script:a = Join-Path $DemoPath 'source-a'; $script:b = Join-Path $DemoPath 'source-b'
        foreach ($p in @($script:a,$script:b,(Join-Path $DemoPath 'holding'))) { New-Item -ItemType Directory -Path $p | Out-Null }
        Copy-Item -LiteralPath $CliPath -Destination $script:exe
        Copy-Item -LiteralPath (Join-Path $repo 'work/assets/orbit.gif') -Destination (Join-Path $script:a 'orbit.gif')
        Copy-Item -LiteralPath (Join-Path $repo 'work/assets/orbit.gif') -Destination (Join-Path $script:b 'orbit-copy.gif')
        Copy-Item -LiteralPath (Join-Path $repo 'work/assets/pulse.gif') -Destination (Join-Path $script:a 'pulse.gif')
        Copy-Item -LiteralPath (Join-Path $repo 'work/assets/pulse.gif') -Destination (Join-Path $DemoPath 'holding/pulse-backup.gif')
        # A GIF comment extension keeps the image intact while making this MIT asset
        # byte-distinct, so the trash test has its own card and never targets pulse.
        $gif = [IO.File]::ReadAllBytes((Join-Path $repo 'work/assets/pulse.gif'))
        if ($gif[$gif.Length - 1] -ne 0x3b) { throw 'Неожиданный формат исходного GIF.' }
        $special = New-Object byte[] ($gif.Length + 8)
        [Array]::Copy($gif, 0, $special, 0, $gif.Length - 1)
        [byte[]]$comment = @(0x21,0xfe,0x04,0x47,0x33,0x54,0x21,0x00,0x3b)
        [Array]::Copy($comment, 0, $special, $gif.Length - 1, $comment.Length)
        [IO.File]::WriteAllBytes((Join-Path $script:b 'trash-fixture.gif'), $special)
        [IO.File]::WriteAllBytes((Join-Path $DemoPath 'holding/trash-backup.gif'), $special)
        foreach ($name in @('LICENSE','THIRD_PARTY_NOTICES.md')) { Copy-Item -LiteralPath (Join-Path $repo $name) -Destination (Join-Path $DemoPath $name) }
        Copy-Item -LiteralPath (Join-Path $repo 'work/credits.json') -Destination (Join-Path $DemoPath 'credits.json')
        [IO.File]::WriteAllText((Join-Path $DemoPath 'MEDIA.txt'), "orbit.gif, orbit-copy.gif = work/assets/orbit.gif`r`npulse.gif, pulse-backup.gif = work/assets/pulse.gif`r`ntrash-fixture.gif, trash-backup.gif = work/assets/pulse.gif with GIF comment extension (MIT)`r`n", $utf8)
        Invoke-Cli @('library','init',$script:library) | Out-Null
        $sourceA = Invoke-Cli @('source','add',$script:library,$script:a)
        $sourceB = Invoke-Cli @('source','add',$script:library,$script:b)
        Update | Out-Null
        $query = Join-Path $DemoPath 'query.json'; [IO.File]::WriteAllText($query,'{}',$utf8)
        $result = Invoke-Cli @('search',$script:library,$query)
        $duplicate = @($result.items | Where-Object { $_.name -like 'orbit*' })
        $single = @($result.items | Where-Object { $_.name -eq 'pulse.gif' })
        $trash = @($result.items | Where-Object { $_.name -eq 'trash-fixture.gif' })
        if ($duplicate.Count -ne 1 -or $single.Count -ne 1 -or $trash.Count -ne 1 -or $result.total -ne 3) { throw 'Ожидались три карточки из четырёх файлов.' }
        $tag = (Invoke-Cli @('tag','create',$script:library,'G3')).id
        $collection = (Invoke-Cli @('collection','create',$script:library,'Проверка')).id
        $patch = Join-Path $DemoPath 'patch.json'
        [IO.File]::WriteAllText($patch, (@{ add_tags=@($tag); add_collections=@($collection) } | ConvertTo-Json), $utf8)
        Invoke-Cli @('item','assign',$script:library,$patch,$duplicate[0].id,$single[0].id,$trash[0].id) | Out-Null
        foreach ($id in @($duplicate[0].id,$single[0].id,$trash[0].id)) { Invoke-Cli @('item','edit',$script:library,$id,'note','Разметка сохранена') | Out-Null; Invoke-Cli @('item','edit',$script:library,$id,'favorite','true') | Out-Null }
        $script:state = [pscustomobject]@{ sourceA=$sourceA.id; sourceB=$sourceB.id; duplicate=$duplicate[0].id; single=$single[0].id; trash=$trash[0].id; tag=$tag; collection=$collection }
        [IO.File]::WriteAllText((Join-Path $DemoPath 'demo.json'), ($script:state | ConvertTo-Json), $utf8)
        $helper = Join-Path $PSScriptRoot 'demo-sources.ps1'
        $launcher = "@echo off`r`npowershell.exe -NoProfile -File `"$helper`" -DemoPath `"%~dp0.`"`r`nif errorlevel 1 pause`r`n"
        [IO.File]::WriteAllText((Join-Path $DemoPath 'Start-G3.cmd'), $launcher, $utf8)
    } else {
        $DemoPath = [IO.Path]::GetFullPath($DemoPath).TrimEnd('\')
        if (!$DemoPath.StartsWith($base + '\', [StringComparison]::OrdinalIgnoreCase) -or ([IO.Path]::GetDirectoryName($DemoPath) -ine $base)) { throw 'Допустим только отдельный каталог внутри .local/g3.' }
        Guard
        $script:exe = Join-Path $DemoPath 'refshelf.exe'; $script:library = Join-Path $DemoPath 'library'
        $script:a = Join-Path $DemoPath 'source-a'; $script:b = Join-Path $DemoPath 'source-b'
        Assert-PlainPath (Join-Path $DemoPath 'demo.json'); Assert-PlainPath $script:exe
        $script:state = Get-Content -LiteralPath (Join-Path $DemoPath 'demo.json') -Raw -Encoding UTF8 | ConvertFrom-Json
    }
    Write-Host "Демонстрация: $DemoPath" -ForegroundColor Green
    Write-Host "Запуск: $(Join-Path $DemoPath 'Start-G3.cmd')"
    if ($PrepareOnly) { return }
    if ($CheckOnly) {
        foreach ($id in @($script:state.duplicate,$script:state.single,$script:state.trash) | Where-Object { $_ }) {
            $item = Info $id
            if ($item.id -ne $id -or $item.note -ne 'Разметка сохранена' -or !$item.favorite -or @($item.tags) -notcontains $script:state.tag -or @($item.collections) -notcontains $script:state.collection) { throw "Разметка карточки $id не совпадает." }
        }
        Invoke-Cli @('library','check',$script:library) | Out-Null
        Write-Host 'PASS: карточки, разметка и library check. Сценарии меню отдельно проверяет владелец.' -ForegroundColor Green
        return
    }
    do {
        Write-Host "`n1 Показать карточки и уведомления | 2 Переименовать pulse внешним способом"
        Write-Host '3 Дубликат: переместить основной файл и проверить запасной | 4 Вернуть дубликат'
        Write-Host '5 Спрятать/вернуть папку A и обновить | 6 Проверить cleanup недоступной папки'
        Write-Host '7 Убрать pulse и архивировать | 8 Вернуть pulse из резервной копии'
        Write-Host '9 Отключить/подключить источник A | 10 Обновить | 11 Корзина | 12 Вернуть fixture | 0 Выход'
        $choice = Read-Host 'Действие'
        try {
            Guard
            switch ($choice) {
                '1' { Show-All }
                '2' {
                    $one = Join-Path $script:a 'pulse.gif'; $two = Join-Path $script:a 'pulse-renamed.gif'
                    if (Test-Path -LiteralPath $one) { Move-Safe $one $two } else { Move-Safe $two $one }
                    Update | ConvertTo-Json -Depth 10 | Write-Host; Show-Item $script:state.single
                    Write-Host 'Ожидание: тот же ID и разметка, изменился путь.'
                }
                '3' {
                    $item = Info $script:state.duplicate; $path = Local-Path ([string]$item.external_path)
                    if ($path -notin @((Join-Path $script:a 'orbit.gif'),(Join-Path $script:b 'orbit-copy.gif'))) { throw 'Неожиданный основной путь.' }
                    Move-Safe $path (Join-Path $DemoPath ('holding/' + [IO.Path]::GetFileName($path)))
                    Update | ConvertTo-Json -Depth 10 | Write-Host; Show-Item $script:state.duplicate
                    Write-Host 'Ожидание: тот же ID, основной путь переключился на вторую копию.'
                }
                '4' {
                    foreach ($pair in @(@('orbit.gif',$script:a),@('orbit-copy.gif',$script:b))) { $held=Join-Path $DemoPath ('holding/'+$pair[0]); if (Test-Path -LiteralPath $held) { Move-Safe $held (Join-Path $pair[1] $pair[0]) } }
                    Update | ConvertTo-Json -Depth 10 | Write-Host; Show-Item $script:state.duplicate
                }
                '5' {
                    $hidden = Join-Path $DemoPath 'hidden-a'
                    if (Test-Path -LiteralPath $script:a) { Move-Safe $script:a $hidden } else { Move-Safe $hidden $script:a }
                    Update -Offline | ConvertTo-Json -Depth 10 | Write-Host; Show-Item $script:state.single
                    Write-Host 'Ожидание: при скрытой A source_unavailable; после возврата доступен.'
                }
                '6' { Invoke-Cli @('source','cleanup',$script:library,$script:state.single) | ConvertTo-Json -Depth 10 | Write-Host; Write-Host 'При скрытой A ожидается archived: false.' }
                '7' {
                    $item = Info $script:state.single; $path = Local-Path ([string]$item.external_path)
                    if ($path -notin @((Join-Path $script:a 'pulse.gif'),(Join-Path $script:a 'pulse-renamed.gif'))) { throw 'Верните источник A и убедитесь, что pulse доступен.' }
                    Move-Safe $path (Join-Path $DemoPath ('holding/' + [IO.Path]::GetFileName($path)))
                    Update | ConvertTo-Json -Depth 10 | Write-Host
                    Invoke-Cli @('source','cleanup',$script:library,$script:state.single) | ConvertTo-Json -Depth 10 | Write-Host; Show-Item $script:state.single
                    Write-Host 'Ожидание: archived: true, ID и разметка сохранены.'
                }
                '8' {
                    $target = Join-Path $script:a 'pulse.gif'; Assert-PlainPath $target
                    if ((Info $script:state.single).state -ne 'archived') { throw 'Сначала выполните пункт 7 до архивирования.' }
                    if ((Test-Path -LiteralPath $target) -or (Test-Path -LiteralPath (Join-Path $script:a 'pulse-renamed.gif'))) { throw 'Файл pulse уже существует.' }
                    Assert-PlainPath (Join-Path $DemoPath 'holding/pulse-backup.gif')
                    Copy-Item -LiteralPath (Join-Path $DemoPath 'holding/pulse-backup.gif') -Destination $target
                    Update | ConvertTo-Json -Depth 10 | Write-Host; Show-Item $script:state.single
                    Invoke-Cli @('notification','list',$script:library) | ConvertTo-Json -Depth 10 | Write-Host
                    Write-Host 'Ожидание: прежний ID и разметка, непрочитанное уведомление rediscovered.'
                }
                '9' {
                    $sources = @(Invoke-Cli @('source','list',$script:library))
                    if (@($sources | Where-Object { $_.id -eq $script:state.sourceA }).Count) { Invoke-Cli @('source','remove',$script:library,$script:state.sourceA) | ConvertTo-Json | Write-Host; Write-Host 'Источник отключён; исходные файлы остались на месте.' }
                    else { Invoke-Cli @('source','add',$script:library,$script:a) | ConvertTo-Json | Write-Host; Update | ConvertTo-Json -Depth 10 | Write-Host; Write-Host 'Ожидание: тот же ID, разметка и уведомление о возвращении.' }
                    Show-Item $script:state.single
                }
                '10' { Update | ConvertTo-Json -Depth 10 | Write-Host }
                '11' {
                    $path = Assert-TrashFixture
                    Write-Host "В системную корзину будет отправлен ТОЛЬКО специальный файл:`n$path" -ForegroundColor Yellow
                    Write-Host "Карточка: $($script:state.trash). Корзина не будет очищена."
                    $confirm = Read-Host 'Для подтверждения введите TRASH; любая другая строка отменяет действие'
                    if ($confirm -cne 'TRASH') { Write-Host 'Отменено; команда не вызвана.'; break }
                    $checked = Assert-TrashFixture
                    if ($checked -ine $path) { throw 'Путь fixture изменился после подтверждения.' }
                    $result = Invoke-Cli @('item','trash',$script:library,$script:state.trash)
                    Write-Host 'Ответ команды:'; $result | ConvertTo-Json -Depth 10 | Write-Host
                    $after = Info $script:state.trash
                    $after | ConvertTo-Json -Depth 10 | Write-Host
                    if ($after.state -ne 'archived' -or (Test-Path -LiteralPath $path)) { throw 'Не подтверждены архивирование и отсутствие файла. Проверьте ответ CLI.' }
                    Write-Host 'Карточка архивирована. Проверьте ID и разметку; вернуть копию можно пунктом 12.'
                }
                '12' {
                    if (!$script:state.trash) { throw 'В этой демонстрации нет fixture корзины.' }
                    $target = Join-Path $script:b 'trash-fixture.gif'; $backup = Join-Path $DemoPath 'holding/trash-backup.gif'
                    Guard; Assert-PlainPath $target; Assert-PlainPath $backup
                    $archived = Info $script:state.trash
                    if ($archived.state -ne 'archived' -or $archived.id -ne $script:state.trash) { throw 'Сначала необходимо успешное архивирование fixture.' }
                    if (Test-Path -LiteralPath $target) { throw 'Файл уже существует; перезапись запрещена.' }
                    if (!(Test-Path -LiteralPath $backup -PathType Leaf)) { throw 'Резервная копия отсутствует.' }
                    if ((Get-FileHash -LiteralPath $backup -Algorithm SHA256).Hash -ine $archived.fingerprint) { throw 'Резервная копия не соответствует архивированной карточке.' }
                    Copy-Item -LiteralPath $backup -Destination $target
                    Update | ConvertTo-Json -Depth 10 | Write-Host
                    Show-Item $script:state.trash
                    Invoke-Cli @('notification','list',$script:library) | ConvertTo-Json -Depth 10 | Write-Host
                    Write-Host 'Ожидание: прежний ID и разметка, непрочитанное уведомление о возвращении.'
                }
                '0' { }
                default { Write-Host 'Введите номер из меню.' }
            }
        } catch { Write-Host "Ошибка: $($_.Exception.Message)" -ForegroundColor Red }
    } while ($choice -ne '0')
} finally { [Console]::OutputEncoding=$oldOut; [Console]::InputEncoding=$oldIn }
