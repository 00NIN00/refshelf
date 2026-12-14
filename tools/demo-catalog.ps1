param(
    [string]$DemoPath,
    [switch]$PrepareOnly,
    [switch]$CheckOnly
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$base = [IO.Path]::GetFullPath((Join-Path $repo '.local/g2'))
$utf8 = New-Object Text.UTF8Encoding($false)
$oldEncoding = [Console]::OutputEncoding
$oldInputEncoding = [Console]::InputEncoding
[Console]::OutputEncoding = $utf8
[Console]::InputEncoding = $utf8

function Assert-PlainPath([string]$Path) {
    $part = [IO.DirectoryInfo]([IO.Path]::GetFullPath($Path))
    while ($null -ne $part) {
        $entry = $null
        try { $entry = Get-Item -LiteralPath $part.FullName -Force -ErrorAction Stop }
        catch [System.Management.Automation.ItemNotFoundException] { }
        if ($entry -and ($entry.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Demo path contains a reparse point: $($part.FullName)"
        }
        if ($part.FullName -eq $repo) { return }
        $part = $part.Parent
    }
    throw 'Demo path must belong to this worktree'
}

function Save-Json($Name, $Value) {
    $path = Join-Path $DemoPath $Name
    [IO.File]::WriteAllText($path, ($Value | ConvertTo-Json -Depth 20), $utf8)
    return $path
}
function Invoke-CLI([string[]]$Arguments) {
    $output = & $script:exe @Arguments --json
    if ($LASTEXITCODE -ne 0) { throw "Команда RefShelf завершилась с кодом $LASTEXITCODE" }
    return ($output | ConvertFrom-Json)
}
function Patch($Ids, $Change) {
    $path = Save-Json 'patch.json' $Change
    Invoke-CLI (@('item', 'assign', $script:library, $path) + @($Ids)) | Out-Null
}
function Search($Query) {
    $path = Save-Json 'query.json' $Query
    return Invoke-CLI @('search', $script:library, $path)
}
function Show-Result($Result) {
    Write-Host "Найдено: $($Result.total)" -ForegroundColor Cyan
    $Result.items | ForEach-Object {
        $tagNames = @($_.tags | ForEach-Object { $script:tagNames[$_] }) -join ', '
        $collections = @($_.collections | ForEach-Object { $script:collectionNames[$_] }) -join ', '
        $star = if ($_.favorite) { '★' } else { '' }
        Write-Host "  $($_.name) $star  | теги: $tagNames | коллекции: $collections"
        if ($_.note) { Write-Host "    $($_.note)" }
    }
}
function Assert-Names($Result, [string[]]$Expected) {
    $actual = @($Result.items | ForEach-Object { $_.name } | Sort-Object)
    $wanted = @($Expected | Sort-Object)
    if (($actual -join '|') -ne ($wanted -join '|')) {
        throw "Ожидалось: $($wanted -join ', '); получено: $($actual -join ', ')"
    }
    Show-Result $Result
}
function Toggle-ForestBlue {
    $item = Invoke-CLI @('item', 'info', $script:library, $script:state.forest)
    if (@($item.tags) -contains $script:state.blue) {
        Patch @($script:state.forest) @{ remove_tags = @($script:state.blue) }
        Write-Host 'Синий тег снят с леса; умная коллекция снова содержит только море.'
    } else {
        Patch @($script:state.forest) @{ add_tags = @($script:state.blue) }
        Write-Host 'Синий тег добавлен лесу; умная коллекция теперь содержит лес и море.'
    }
    return Invoke-CLI @('smart', 'search', $script:library, $script:state.smart)
}

try {
    if (!$DemoPath) {
        Assert-PlainPath $base
        New-Item -ItemType Directory -Path $base -Force | Out-Null
        $DemoPath = Join-Path $base ('catalog-' + (Get-Date -Format 'yyyyMMdd-HHmmss') + '-' + [guid]::NewGuid().ToString('N').Substring(0, 6))
        New-Item -ItemType Directory -Path $DemoPath | Out-Null
        Assert-PlainPath $DemoPath
        $binary = Join-Path $repo 'target/debug/refshelf.exe'
        if (!(Test-Path -LiteralPath $binary)) { throw 'Сначала разработчик должен собрать CLI: cargo build --locked -p refshelf' }
        Copy-Item -LiteralPath $binary -Destination (Join-Path $DemoPath 'refshelf.exe')
        $script:exe = Join-Path $DemoPath 'refshelf.exe'
        $script:library = Join-Path $DemoPath 'library'
        Invoke-CLI @('library', 'init', $script:library) | Out-Null
        $sources = Join-Path $DemoPath 'sources'
        New-Item -ItemType Directory -Path $sources | Out-Null
        $files = [ordered]@{
            'Лес.jpg' = 'photo-1441974231531-c6227db76b6e.jpg'
            'Море.jpg' = 'photo-1518837695005-2083093ee35b.jpg'
            'Горы.jpg' = 'photo-1464822759023-fed622ff2c3b.jpg'
            'Орбиты.gif' = 'orbit.gif'
        }
        $cardIds = @{}
        foreach ($entry in $files.GetEnumerator()) {
            $source = Join-Path $sources $entry.Key
            Copy-Item -LiteralPath (Join-Path $repo ('work/assets/' + $entry.Value)) -Destination $source
            $report = Invoke-CLI @('import', $script:library, $source)
            if (@($report.added).Count -ne 1) { throw 'Не удалось подготовить демонстрационное медиа' }
            $cardIds[$entry.Key] = $report.added[0].id
        }
        $nature = (Invoke-CLI @('tag', 'create', $script:library, 'Природа')).id
        $blue = (Invoke-CLI @('tag', 'create', $script:library, 'Синий')).id
        $hide = (Invoke-CLI @('tag', 'create', $script:library, 'Исключить')).id
        $manual = (Invoke-CLI @('collection', 'create', $script:library, 'Для рисунка')).id
        $extra = (Invoke-CLI @('collection', 'create', $script:library, 'Запасная подборка')).id
        Patch @($cardIds['Лес.jpg'], $cardIds['Море.jpg'], $cardIds['Горы.jpg']) @{ add_tags = @($nature) }
        Patch @($cardIds['Море.jpg'], $cardIds['Горы.jpg'], $cardIds['Орбиты.gif']) @{ add_tags = @($blue) }
        Patch @($cardIds['Горы.jpg']) @{ add_tags = @($hide) }
        Patch @($cardIds['Лес.jpg'], $cardIds['Море.jpg']) @{ add_collections = @($manual) }
        Patch @($cardIds['Лес.jpg']) @{ add_collections = @($extra) }
        Invoke-CLI @('item', 'edit', $script:library, $cardIds['Лес.jpg'], 'note', 'Мягкий свет для рисунка') | Out-Null
        Invoke-CLI @('item', 'edit', $script:library, $cardIds['Лес.jpg'], 'favorite', 'true') | Out-Null
        $saved = Save-Json 'smart-query.json' @{ version = 1; include = @($nature, $blue); exclude = @($hide); match = 'AND' }
        $smart = (Invoke-CLI @('smart', 'create', $script:library, 'Синяя природа без исключённых', $saved)).id
        $script:state = [pscustomobject]@{
            forest = $cardIds['Лес.jpg']; sea = $cardIds['Море.jpg']; mountains = $cardIds['Горы.jpg']; orbit = $cardIds['Орбиты.gif']
            nature = $nature; blue = $blue; hide = $hide; manual = $manual; smart = $smart
        }
        Save-Json 'demo.json' $script:state | Out-Null
        foreach ($notice in @('LICENSE', 'THIRD_PARTY_NOTICES.md')) {
            Copy-Item -LiteralPath (Join-Path $repo $notice) -Destination (Join-Path $DemoPath $notice)
        }
        Copy-Item -LiteralPath (Join-Path $repo 'work/credits.json') -Destination (Join-Path $DemoPath 'credits.json')
        [IO.File]::WriteAllText((Join-Path $DemoPath 'MEDIA.txt'), (($files.GetEnumerator() | ForEach-Object { "$($_.Key) = work/assets/$($_.Value)" }) -join "`r`n"), $utf8)
        $scriptPath = Join-Path $PSScriptRoot 'demo-catalog.ps1'
        $launcher = "@echo off`r`npowershell.exe -NoProfile -File `"$scriptPath`" -DemoPath `"%~dp0.`"`r`nif errorlevel 1 pause`r`n"
        [IO.File]::WriteAllText((Join-Path $DemoPath 'Start-G2.cmd'), $launcher, $utf8)
    } else {
        $DemoPath = [IO.Path]::GetFullPath($DemoPath)
        if (!$DemoPath.StartsWith($base + [IO.Path]::DirectorySeparatorChar, [StringComparison]::OrdinalIgnoreCase)) {
            throw 'Демонстрация открывает только собственные каталоги внутри .local/g2'
        }
        Assert-PlainPath $DemoPath
        $script:state = Get-Content -LiteralPath (Join-Path $DemoPath 'demo.json') -Raw -Encoding UTF8 | ConvertFrom-Json
        $script:exe = Join-Path $DemoPath 'refshelf.exe'
        $script:library = Join-Path $DemoPath 'library'
    }
    $script:tagNames = @{}
    foreach ($tag in (Invoke-CLI @('tag', 'list', $script:library))) { $script:tagNames[$tag.id] = $tag.name }
    $script:collectionNames = @{}
    foreach ($collection in (Invoke-CLI @('collection', 'list', $script:library))) { $script:collectionNames[$collection.id] = $collection.name }
    Write-Host "Каталог проверки: $DemoPath" -ForegroundColor Green
    if ($PrepareOnly) { return }
    $and = @{ version = 1; include = @($script:state.nature, $script:state.blue); match = 'AND' }
    $or = @{ version = 1; include = @($script:state.nature, $script:state.blue); match = 'OR' }
    $not = @{ version = 1; include = @($script:state.nature, $script:state.blue); exclude = @($script:state.hide); match = 'OR' }
    if ($CheckOnly) {
        Assert-Names (Search @{}) @('Лес.jpg', 'Море.jpg', 'Горы.jpg', 'Орбиты.gif')
        Assert-Names (Search $and) @('Море.jpg', 'Горы.jpg')
        Assert-Names (Search $or) @('Лес.jpg', 'Море.jpg', 'Горы.jpg', 'Орбиты.gif')
        Assert-Names (Search $not) @('Лес.jpg', 'Море.jpg', 'Орбиты.gif')
        Assert-Names (Search @{ collection = $script:state.manual }) @('Лес.jpg', 'Море.jpg')
        Assert-Names (Invoke-CLI @('smart', 'search', $script:library, $script:state.smart)) @('Море.jpg')
        Assert-Names (Toggle-ForestBlue) @('Море.jpg', 'Лес.jpg')
        Assert-Names (Toggle-ForestBlue) @('Море.jpg')
        $duplicate = Invoke-CLI @('import', $script:library, (Join-Path $DemoPath 'sources/Лес.jpg'))
        if (@($duplicate.duplicate).Count -ne 1 -or @($duplicate.added).Count -ne 0) { throw 'Ошибка проверки дубля' }
        Invoke-CLI @('library', 'check', $script:library) | Out-Null
        Write-Host 'PASS: CLI G2 smoke; исходные условия восстановлены. G2 принимает владелец.' -ForegroundColor Green
        return
    }
    do {
        Write-Host "`n1 Всё | 2 AND | 3 OR | 4 OR + NOT | 5 Ручная коллекция | 6 Умная"
        Write-Host '7 Добавить/снять синий тег у леса | 8 Повторный импорт леса | 9 Поиск текста'
        Write-Host '10 Изменить заметку леса | 11 Добавить/убрать орбиты в ручной | 12 Свой тег для леса | 0 Выход'
        $choice = Read-Host 'Номер действия'
        switch ($choice) {
            '1' { Show-Result (Search @{}) }
            '2' { Write-Host 'Сначала: море и горы (оба тега).'; Show-Result (Search $and) }
            '3' { Write-Host 'Все четыре (хотя бы один тег).'; Show-Result (Search $or) }
            '4' { Write-Host 'Все, кроме гор: исключение сильнее OR.'; Show-Result (Search $not) }
            '5' { Show-Result (Search @{ collection = $script:state.manual }) }
            '6' { Show-Result (Invoke-CLI @('smart', 'search', $script:library, $script:state.smart)) }
            '7' { Show-Result (Toggle-ForestBlue) }
            '8' {
                $duplicate = Invoke-CLI @('import', $script:library, (Join-Path $DemoPath 'sources/Лес.jpg'))
                Write-Host "Файл уже есть. Пропущено дублей: $(@($duplicate.duplicate).Count); добавлено: $(@($duplicate.added).Count)"
            }
            '9' { Show-Result (Search @{ text = (Read-Host 'Слово из имени, заметки или тега') }) }
            '10' {
                Invoke-CLI @('item', 'edit', $script:library, $script:state.forest, 'note', (Read-Host 'Новая заметка леса')) | Out-Null
                Show-Result (Search @{ collection = $script:state.manual })
            }
            '11' {
                $item = Invoke-CLI @('item', 'info', $script:library, $script:state.orbit)
                if (@($item.collections) -contains $script:state.manual) { Patch @($script:state.orbit) @{ remove_collections = @($script:state.manual) } }
                else { Patch @($script:state.orbit) @{ add_collections = @($script:state.manual) } }
                Show-Result (Search @{ collection = $script:state.manual })
            }
            '12' {
                $tag = Invoke-CLI @('tag', 'create', $script:library, (Read-Host 'Новый тег для леса'))
                $script:tagNames[$tag.id] = $tag.name
                Patch @($script:state.forest) @{ add_tags = @($tag.id) }
                Show-Result (Search @{ include = @($tag.id) })
            }
            '0' { }
            default { Write-Host 'Введите номер из меню.' }
        }
    } while ($choice -ne '0')
} finally {
    [Console]::OutputEncoding = $oldEncoding
    [Console]::InputEncoding = $oldInputEncoding
}
