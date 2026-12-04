param(
    [string]$BaseUrl = "http://127.0.0.1:3000",
    [int]$Requests = 100,
    [int]$Concurrency = 20
)

Write-Host "=== KnowledgeHub Load & Bandwidth Test ===" -ForegroundColor Cyan
Write-Host "Target: $BaseUrl | Requests: $Requests | Concurrency: $Concurrency"

$sw = [System.Diagnostics.Stopwatch]::StartNew()
$jobs = @()
$perWorker = [Math]::Ceiling($Requests / $Concurrency)

for ($w = 0; $w -lt $Concurrency; $w++) {
    $jobs += Start-Job -ScriptBlock {
        param($url, $count)
        $ok = 0
        $fail = 0
        $bytes = 0
        for ($i = 0; $i -lt $count; $i++) {
            try {
                $resp = Invoke-WebRequest -Uri "$url/api/posts?page=1" -UseBasicParsing -Headers @{ "Accept-Encoding" = "gzip" }
                if ($resp.StatusCode -eq 200) {
                    $ok++
                    $bytes += $resp.RawContentLength
                } else {
                    $fail++
                }
            } catch {
                $fail++
            }
        }
        [PSCustomObject]@{ Ok = $ok; Fail = $fail; Bytes = $bytes }
    } -ArgumentList $BaseUrl, $perWorker
}

$results = $jobs | Wait-Job | Receive-Job
$jobs | Remove-Job
$sw.Stop()

$totalOk = ($results | Measure-Object -Property Ok -Sum).Sum
$totalFail = ($results | Measure-Object -Property Fail -Sum).Sum
$totalBytes = ($results | Measure-Object -Property Bytes -Sum).Sum
$sec = [Math]::Max($sw.Elapsed.TotalSeconds, 0.001)
$rps = [Math]::Round($totalOk / $sec, 2)
$mbps = [Math]::Round(($totalBytes / 1MB) / $sec, 2)

Write-Host "Completed in $([Math]::Round($sec, 2))s" -ForegroundColor Green
Write-Host "Success: $totalOk | Failed: $totalFail"
Write-Host "Throughput: $rps req/s | Bandwidth: $mbps MB/s"
