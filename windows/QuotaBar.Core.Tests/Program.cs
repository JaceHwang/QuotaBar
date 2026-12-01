using System.Text.Json;
using QuotaBar.Core;

if(args.Contains("--hold-error-pipe")) { await Task.Delay(15000); return 0; }
if(args.Contains("app-server") && Environment.GetEnvironmentVariable("QUOTABAR_PIPE_FIXTURE")=="1") {
    var child=new System.Diagnostics.ProcessStartInfo(Environment.ProcessPath!) { UseShellExecute=false,CreateNoWindow=true }; child.ArgumentList.Add("--hold-error-pipe");
    using var process=System.Diagnostics.Process.Start(child)!; Console.WriteLine(process.Id); Console.Out.Flush();
    while(await Console.In.ReadLineAsync() is not null) { }
    return 0;
}
if(args.Contains("--update-channel-tests")) { UpdateChannelStoreTests.Run();return 0; }
if(args.Contains("--installer-compatibility-tests")) { InstallerCompatibilityTests.Run();return 0; }
if(args.Contains("--update-resume-tests")) { await UpdateResumeTests.Run();return 0; }
if(args.Contains("--update-cache-tests")) { await UpdateDownloadTests.CacheTests();return 0; }
if(args.Contains("--reminder-persistence-tests")) { ReminderPersistenceTests.Run();return 0; }
if(args.Contains("--windows-reliability-settings")) { WindowsReliabilityTests.Settings();return 0; }
if(args.Contains("--windows-reliability-readiness")) { await WindowsReliabilityTests.Readiness();return 0; }
UpdateChannelStoreTests.Run();
ReminderPersistenceTests.Run();
await UpdateResumeTests.Run();
WindowsReliabilityTests.Settings();
await WindowsReliabilityTests.Readiness();
var tests = new (string Name, Action Run)[] {
    ("beta consent requires both confirmations and disables without touching other preferences", () => {
        var dir=Path.Combine(Path.GetTempPath(),"quotabar-consent-"+Guid.NewGuid()); Directory.CreateDirectory(dir);
        try {
            var store=new UpdateChannelStore(Path.Combine(dir,"channel.json")); var consent=new BetaConsent(store);
            var steps=new List<int>();
            Check(!consent.Persisted && !consent.Effective,"disabled by default");
            Check(!consent.Enable(step=> { steps.Add(step);return step==1; }) && steps.SequenceEqual(new[]{1,2}) && !store.Load(),"second cancellation leaves disabled");
            steps.Clear(); Check(consent.Enable(step=> { steps.Add(step);return true; }) && steps.SequenceEqual(new[]{1,2}) && store.Load(),"both confirmations save enabled");
            consent.Suspend(); Check(consent.Persisted && !consent.Effective,"suspended before durable disable"); consent.FinishDisable();
            Check(!store.Load() && !consent.Persisted && !consent.Effective,"disabled persists");
        } finally { Directory.Delete(dir,true); }
    }),
    ("full beta identity cannot become legacy stable", () => {
        string Proof(string v)=>"{\"kind\":\"release\",\"workingTreeDirty\":false,\"version\":\""+v+"\",\"releaseTag\":\"v"+v+"\",\"sourceCommit\":\""+new string('b',40)+"\"}";
        Check(ProductIdentity.Resolve("1.8.0","1.8.0-beta.1",Proof("1.8.0-beta.1")).Version=="1.8.0-beta.1","beta identity");
        Check(ProductIdentity.Resolve("1.8.0",null,Proof("1.8.0")).Version=="1.8.0","legacy stable identity");
        Throws(()=>ProductIdentity.Resolve("1.8.0",null,Proof("1.8.0-beta.1")));
        Throws(()=>ProductIdentity.Resolve("1.8.0","1.8.0-beta.2",Proof("1.8.0-beta.1")));
        Throws(()=>ProductIdentity.Resolve("1.8.0",null,"{}"));
        Throws(()=>ProductIdentity.Resolve("1.8.0","1.8.0-beta.1","{\"kind\":\"release\",\"workingTreeDirty\":false,\"version\":\"1.8.0-beta.1\",\"releaseTag\":\"v1.8.0-beta.1\"}"));
        var candidate=ProductIdentity.Resolve("1.8.0","1.8.0-beta.1","{\"kind\":\"local-development-candidate\",\"workingTreeDirty\":true,\"version\":\"1.8.0-beta.1\",\"releaseTag\":null}");
        Check(candidate.Development && candidate.Version=="1.8.0-beta.1","beta candidate remains clearly identified");
        Throws(()=>ProductIdentity.Resolve("1.8.0",null,"{\"kind\":\"local-development-candidate\",\"workingTreeDirty\":true}"));
    }),
    ("beta consent defaults off persists and quarantines corruption", () => {
        var dir=Path.Combine(Path.GetTempPath(),"quotabar-beta-"+Guid.NewGuid()); Directory.CreateDirectory(dir);
        try {
            var path=Path.Combine(dir,"update-channel.json"); var other=Path.Combine(dir,"preferences.json"); File.WriteAllText(other,"keep");
            var store=new UpdateChannelStore(path); Check(!store.Load(),"fresh consent off"); store.Save(true);
            Check(new UpdateChannelStore(path).Load(),"consent survives restart");
            File.WriteAllText(path,"{\"schema\":1,\"betaEnabled\":\"yes\"}"); Check(!store.Load(),"corrupt consent off");
            Check(File.ReadAllText(other)=="keep" && Directory.GetFiles(dir,"update-channel.json.corrupt-*").Length==1,"corruption retained and unrelated settings untouched");
            var blocked=Path.Combine(dir,"blocked"); File.WriteAllText(blocked,"not a directory");
            var failed=false; try { new UpdateChannelStore(Path.Combine(blocked,"channel.json")).Save(true); } catch(IOException) { failed=true; }
            Check(failed,"save failure propagates");
        } finally { Directory.Delete(dir,true); }
    }),
    ("beta opt-in selects newest permitted version and isolates malformed beta", () => {
        var json="""{"schemaVersion":1,"stable":{"windows-x64":{"version":"1.7.0","minOS":"10.0","releaseNotesURL":"https://github.com/JaceHwang/QuotaBar/releases/tag/v1.7.0"}},"beta":{"windows-x64":{"version":"1.8.0-beta.11","minOS":"10.0","releaseNotesURL":"https://github.com/JaceHwang/QuotaBar/releases/tag/v1.8.0-beta.11"}}}""";
        var off=UpdateFeed.Select(json,"windows-x64","1.6.0","10.0",false); Check(off.Release?.Version=="1.7.0"&&!off.BetaError,"opt out stable");
        var on=UpdateFeed.Select(json,"windows-x64","1.8.0-beta.2","10.0",true); Check(on.Release?.Version=="1.8.0-beta.11"&&!on.BetaError,"opt in beta order");
        var bad=json.Replace("1.8.0-beta.11","1.8.0-beta.0"); var fallback=UpdateFeed.Select(bad,"windows-x64","1.6.0","10.0",true);
        Check(fallback.Release?.Version=="1.7.0"&&fallback.BetaError,"invalid beta isolated");
        Check(!UpdateFeed.Select(bad,"windows-x64","1.6.0","10.0",false).BetaError,"disabled beta ignored");
        var invalidStable=json.Replace("\"minOS\":\"10.0\"", "\"minOS\":\"broken\"",StringComparison.Ordinal);
        Throws(()=>UpdateFeed.Select(invalidStable,"windows-x64","1.7.0","10.0",true));
        var invalidOldBeta=json.Replace("\"version\":\"1.8.0-beta.11\"","\"summary\":42,\"version\":\"1.8.0-beta.11\"");
        Check(UpdateFeed.Select(invalidOldBeta,"windows-x64","1.9.0","10.0",true).BetaError,"invalid beta is reported even when older");
        Check(ProductVersion.Parse("1.7.0-beta.2").CompareTo(ProductVersion.Parse("1.7.0-beta.11"))<0,"numeric beta ordering");
        Check(ProductVersion.Parse("1.7.0-beta.11").CompareTo(ProductVersion.Parse("1.7.0"))<0,"stable follows beta");
        foreach(var invalid in new[]{"1.0.0-beta.0","1.0.0-beta.01","65535.0.0","1.0.0-rc.1","1.0.0-beta.2147483648","1.0.0+meta"}) Throws(()=>ProductVersion.Parse(invalid));
    }),
    ("stable release upgrades installed beta of same numeric version", () => {
        var json="""{"schemaVersion":1,"stable":{"windows-x64":{"version":"1.7.0","minOS":"10.0","releaseNotesURL":"https://github.com/JaceHwang/QuotaBar/releases/tag/v1.7.0"}}}""";
        Check(UpdateFeed.Available(json,"windows-x64","1.7.0-beta.11","10.0")?.Version=="1.7.0","stable version supersedes beta");
    }),
    ("floating background transparency defaults, clamps and persists", () => {
        Check(new Preferences().FloatingBackgroundTransparency==20,"default20");
        foreach(var (input,expected) in new[]{(-4d,0d),(110d,100d),(65d,65d),(double.NaN,20d)}) Check((new Preferences { FloatingBackgroundTransparency=input }).Validated().FloatingBackgroundTransparency==expected,"validated background percentage");
        var path=Path.Combine(Path.GetTempPath(),Guid.NewGuid()+".json");try { var store=new PreferencesStore(path);store.Save(new Preferences { FloatingBackgroundTransparency=65 });Check(store.Load().FloatingBackgroundTransparency==65,"persisted percentage");File.WriteAllText(path,"{}");Check(store.Load().FloatingBackgroundTransparency==20,"old preferences default"); } finally { File.Delete(path); }
    }),
    ("renamed repository uses canonical update endpoint and release URL", () => {
        Check(UpdateFeed.Endpoint.AbsoluteUri=="https://jacehwang.github.io/QuotaBar/updates.json","canonical update endpoint");
        Check(ProductLinks.OfficialWebsite.AbsoluteUri=="https://jacehwang.github.io/QuotaBar/","canonical official website URL");
        Check(ProductLinks.OfficialWebsiteDisplay=="jacehwang.github.io/QuotaBar","canonical official website display");
        Check(ProductLinks.Repository.AbsoluteUri=="https://github.com/JaceHwang/QuotaBar","canonical repository URL");
        Check(ProductLinks.Issues.AbsoluteUri=="https://github.com/JaceHwang/QuotaBar/issues","canonical issues URL");
        var feed="""{"schemaVersion":1,"stable":{"windows-x64":{"version":"1.1.0","minOS":"10.0","releaseNotesURL":"https://github.com/JaceHwang/QuotaBar/releases/tag/v1.1.0"}}}""";
        Check(UpdateFeed.Available(feed,"windows-x64","1.0.1","11.0")?.Version=="1.1.0","canonical release accepted");
        var rejected=false; try { UpdateFeed.Available(feed.Replace("/QuotaBar/","/QuotaBar-evil/"),"windows-x64","1.0.1","11.0"); } catch(FormatException) { rejected=true; }
        Check(rejected,"lookalike repository remains rejected");
    }),
    ("updates select platform and compare numeric stable versions", () => {
        var json="""{"schemaVersion":1,"stable":{"windows-x64":{"version":"0.10.0","minOS":"10.0","releaseNotesURL":"https://github.com/JaceHwang/codex-usage-sidebar/releases/tag/v0.10.0"},"macos-arm64":{"version":"9.0.0","minOS":"14.0","releaseNotesURL":"https://github.com/JaceHwang/codex-usage-sidebar/releases/tag/v9.0.0"}}}""";
        Check(UpdateFeed.Available(json,"windows-x64","0.9.0","10.0")?.Version=="0.10.0","numeric ordering and platform filter");
        Check(UpdateFeed.Available(json,"windows-x64","0.10.0","10.0") is null,"same version no update");
        Check(UpdateFeed.Available(json,"windows-x64","1.0.0","10.0") is null,"no downgrade");
        Check(UpdateFeed.Available(json,"windows-x64","0.9.0","9.0") is null,"minimum OS");
        foreach(var invalid in new[]{json.Replace("0.10.0","0.10.0-beta.1"),json.Replace("https://github.com","https://evil.example"),json.Replace("0.10.0","00.10.0")}) {
            var rejected=false; try { UpdateFeed.Available(invalid,"windows-x64","0.9.0","10.0"); } catch(FormatException) { rejected=true; }
            Check(rejected,"unsafe or malformed stable entry rejected");
        }
        var notesJson=json.Replace("\"minOS\":\"10.0\"","\"minOS\":\"10.0\",\"summary\":\"Fix quota refresh\",\"releaseNotes\":\"Full changes\"");
        Check(UpdateFeed.Available(notesJson,"windows-x64","0.9.0","10.0")!.Summary=="Fix quota refresh","embedded update summary retained");
        var bounded=UpdateFeed.Available(notesJson.Replace("Fix quota refresh",new string('中',300)).Replace("Full changes",new string('中',17000)),"windows-x64","0.9.0","10.0")!;
        Check(bounded.Summary!.Length==240 && bounded.ReleaseNotes!.Length==16000,"remote notes bounded");
        Check(UpdateFeed.Available(json,"windows-x64","0.9.0","10.0")!.Summary is null,"legacy feed notes optional");
        var policy=new UpdateReminderPolicy(); var now=DateTimeOffset.UtcNow;
        Check(policy.ShouldNotify("0.10.0",now),"initial notification");
        policy=policy with { NotifiedVersion="0.10.0",SkippedVersion="0.11.0" };
        var restored=JsonSerializer.Deserialize<UpdateReminderPolicy>(JsonSerializer.Serialize(policy))!;
        Check(!restored.ShouldNotify("0.10.0",now) && !restored.ShouldNotify("0.11.0",now),"restart dedup and skip");
        Check(!(policy with { SnoozeUntil=now.AddDays(1) }).ShouldNotify("0.12.0",now),"snooze");
    }),
    ("detail countdown uses consistent days and hours without changing tray text", () => {
        var now=new DateTimeOffset(2026,10,13,12,32,0,TimeSpan.FromHours(8)); var copy=new Copy("zh-CN");
        Check(copy.DetailCountdown(now.AddHours(4).AddMinutes(59),now)=="0天4小时","sub-day interval includes zero days");
        Check(copy.DetailCountdown(now.AddDays(3).AddHours(23),now)=="3天23小时","full days and remainder hours");
        Check(copy.DetailCountdown(now.AddMinutes(59),now)=="0天0小时","under hour consistent units");
        Check(copy.DetailCountdown(now.AddDays(-1),now)=="0天0小时","elapsed interval clamps zero");
        Check(new Copy("zh-TW").DetailCountdown(now.AddHours(24),now)=="1天0小時","traditional units");
        Check(new Copy("en").DetailCountdown(now.AddHours(49),now)=="2d 1h","English units");
        Check(copy.Countdown(now.AddHours(4).AddMinutes(59),now)=="4小时 59分钟","existing tooltip countdown unchanged");
    }),
    ("legacy flag migration preserves unrelated configuration", () => {
        var dir=Path.Combine(Path.GetTempPath(),"quotabar-legacy-"+Guid.NewGuid()); Directory.CreateDirectory(dir);
        try {
            var path=Path.Combine(dir,"config.toml");
            var text="""
                [plugins."codex-usage-sidebar@codex-usage-sidebar"]
                enabled = true # keep comment
                [plugins."other"]
                enabled = true
                """.Replace("\r\n","\n").Replace("\n","\r\n")+"\r\n";
            File.WriteAllText(path,text); var flag=new LegacyPluginFlag(path); Check(flag.Read()==true,"known legacy enabled"); flag.Set(false);
            Check(File.ReadAllText(path)==text.Replace("enabled = true #","enabled = false #"),"only known flag modified"); flag.Set(true); Check(File.ReadAllText(path)==text,"exact logical restore");
        } finally { Directory.Delete(dir,true); }
    }),
    ("tray mouse-down and native click form one dismissal", () => {
        var gate=new TrayClickGate(); gate.BeginMouseDown(); gate.OutsideDismissed();
        Check(gate.SuppressTrayClick(),"native click does not reopen outside-dismissed card");
        Check(!gate.SuppressTrayClick(),"suppression consumed once");
        gate.BeginMouseDown(); gate.OutsideDismissed(); gate.BeginMouseDown();
        Check(!gate.SuppressTrayClick(),"new mouse press can reopen tray detail");
    }),
    ("malformed token cycle dates degrade without overflow", () => {
        var primary=new QuotaWindow(0,100,DateTimeOffset.UnixEpoch,int.MaxValue);
        var quota=new QuotaSnapshot(primary,null,null,null,null,DateTimeOffset.UtcNow);
        Throws(()=>TokenWindow.Days(new TokenUsage([],null,null,null,null,null),quota,DateTimeOffset.UtcNow));
    }),
    ("shared quota response and Bank", () => {
        var q = QuotaDecoder.Decode(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "contracts/rate-limits/read-response.json")));
        Check(q.Primary.RemainingPercent == 76 && q.Secondary?.RemainingPercent == 98, "remaining quota");
        Check(q.Bank?.AvailableCount == 2 && q.Bank.Credits?.Count == 2, "bank details");
    }),
    ("absent and invalid primary are unavailable", () => {
        Throws(() => QuotaDecoder.Decode("{\"result\":{\"rateLimits\":{\"primary\":{\"usedPercent\":false,\"resetsAt\":100}}}}"));
        Throws(() => QuotaDecoder.Decode("{\"result\":{\"rateLimits\":{}}}"));
    }),
    ("notification preserves supplementary Bank", () => {
        var old = QuotaDecoder.Decode(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "contracts/rate-limits/read-response.json")));
        var updated = QuotaDecoder.Decode(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "contracts/rate-limits/updated-notification.json")), notification: true);
        Check(updated.MergeSupplementary(old).Bank?.AvailableCount == 2, "bank remains");
    }),
    ("click suppression and independent lock", () => {
        var state = new DetailInteractionState(); state.UpdatePointer(true);
        Check(state.ShouldShow, "hover"); state.TogglePinned(true); state.TogglePinned(true);
        Check(!state.ShouldShow, "second click stays dismissed"); state.UpdatePointer(false); state.UpdatePointer(true);
        Check(state.ShouldShow, "hover restores after exit"); state.ToggleLocked(true); state.DismissOutside();
        Check(state.ShouldShow, "outside does not unlock"); state.Reset(); Check(!state.ShouldShow, "close clears lock");
    }),
    ("context-menu reset dismisses locked detail until fresh hover", () => {
        var state=new DetailInteractionState(); state.UpdatePointer(true); state.ToggleLocked(true);
        state.DismissForContextMenu(); state.UpdatePointer(true);
        Check(!state.ShouldShow && !state.IsLocked && !state.IsPinned,"context menu reset suppresses stationary pointer and clears lock");
        state.UpdatePointer(false); Check(!state.ShouldShow,"leaving stays hidden");
        state.UpdatePointer(true); Check(state.ShouldShow,"fresh hover after exit reopens detail");
    }),
    ("refresh timeout and bounded backoff", () => {
        var now = DateTimeOffset.Parse("2026-10-12T00:00:00Z"); var s = new RefreshState();
        s.Received(now); Check(!s.ShouldRefresh(now.AddSeconds(59)) && s.ShouldRefresh(now.AddSeconds(60)), "60 second interval");
        for (var i=0;i<8;i++) s.Error("account/rateLimits/read", "network", now);
        Check(!s.ShouldRefresh(now.AddSeconds(299)) && s.ShouldRefresh(now.AddSeconds(300)), "300 cap");
        s.Error("account/rateLimits/read", "401", now); Check(s.Phase==Phase.NeedsLogin && !s.ShouldRefresh(now.AddHours(1)), "authentication stops polling");
    }),
    ("settings survive close and reject corrupt positions", () => {
        var dir = Path.Combine(Path.GetTempPath(), "quotabar-test-"+Guid.NewGuid()); Directory.CreateDirectory(dir);
        try {
            var store = new PreferencesStore(Path.Combine(dir,"preferences.json")); var p = store.Load();
            Check(p.FloatingEnabled && p.ShowsQuotaInformation, "independent defaults");
            store.Save(p with { FloatingEnabled=false, FloatingX=-500, FloatingY=80 });
            var restored=store.Load(); Check(!restored.FloatingEnabled && restored.ShowsQuotaInformation && restored.FloatingX==-500, "persisted hidden and negative position");
            File.WriteAllText(store.Path, "broken json"); Check(store.Load().FloatingEnabled, "corrupt settings fallback");
        } finally { Directory.Delete(dir,true); }
    }),
    ("token values must be integral and nonnegative", () => {
        var t=TokenDecoder.Decode("{\"result\":{\"dailyUsageBuckets\":[{\"startDate\":\"2026-10-12\",\"tokens\":42}],\"summary\":{\"lifetimeTokens\":42}}}");
        Check(t.Days.Count==1 && t.Days[0].Tokens==42, "tokens available");
        var decimalTokens=TokenDecoder.Decode("{\"result\":{\"dailyUsageBuckets\":[{\"startDate\":\"2026-10-12\",\"tokens\":42.0}]}}");
        Check(decimalTokens.Days[0].Tokens==42,"integral decimal JSON matches macOS parser");
        Throws(()=>TokenDecoder.Decode("{\"result\":{\"dailyUsageBuckets\":[{\"startDate\":\"2026-10-12\",\"tokens\":-1}]}}"));
    })
};
var failed=0;
try { await UpdateDownloadTests.Run();
ApplicationUpdateTransactionTests.Run();
await ApplicationUpdateOperationTests.Run(); } catch(Exception e) { failed++; Console.Error.WriteLine("FAIL update download: "+e); }
try { TrustedUpdateReleaseTests.Run(); } catch(Exception e) { failed++; Console.Error.WriteLine("FAIL trusted update: "+e); }
try { BarkTests.Run(); } catch(Exception e) { failed++; Console.Error.WriteLine("FAIL Bark: "+e); }
try { ExperienceTests.Run(); } catch(Exception e) { failed++; Console.Error.WriteLine("FAIL experience: "+e); }
try { QuotaWarningTests.Run(); } catch(Exception e) { failed++; Console.Error.WriteLine("FAIL quota warnings: "+e); }
try { MessageCenterTests.Run(); } catch(Exception e) { failed++; Console.Error.WriteLine("FAIL message center: "+e); }
try { NotificationPolicyTests.Run(); } catch(Exception e) { failed++; Console.Error.WriteLine("FAIL notification policy: "+e); }
try { NotificationPresentationTests.Run(); } catch(Exception e) { failed++; Console.Error.WriteLine("FAIL presentation: "+e); }
foreach(var test in tests) {
    try { test.Run(); Console.WriteLine("PASS "+test.Name); }
    catch(Exception e) { failed++; Console.Error.WriteLine("FAIL "+test.Name+": "+e.Message); }
}
Console.WriteLine($"{tests.Length-failed}/{tests.Length} behavioral tests passed");
try { await ProtocolTests.Run(); Console.WriteLine("PASS runtime protocol lifecycle"); }
catch(Exception e) { failed++; Console.Error.WriteLine("FAIL runtime protocol lifecycle: "+e.Message); }
try { await AccountRegressionTests.Run(); }
catch(Exception e) { failed++; Console.Error.WriteLine("FAIL account regressions: "+e.Message); }
try { InstallerTests.Run(); Console.WriteLine("PASS install, upgrade, rollback, failure recovery and uninstall"); }
catch(Exception e) { failed++; Console.Error.WriteLine("FAIL install transaction: "+e.Message); }
try { InstallerCompatibilityTests.Run(); }
catch(Exception e) { failed++; Console.Error.WriteLine("FAIL installer compatibility: "+e.Message); }
try { await RuntimeIntegrationTests.InheritedPipeExit(); }
catch(Exception e) { failed++; Console.Error.WriteLine("FAIL inherited runtime pipe cleanup: "+e.Message); }
if(Environment.GetEnvironmentVariable("QUOTABAR_TEST_RUNTIME") is string executable) {
    try { await RuntimeIntegrationTests.Run(executable); }
    catch(Exception e) { failed++; Console.Error.WriteLine("FAIL official runtime integration: "+e.Message); }
}
return failed==0 ? 0 : 1;
static void Check(bool value,string message) { if(!value) throw new Exception(message); }
static void Throws(Action run) { try { run(); } catch(FormatException) { return; } throw new Exception("Expected invalid-data rejection"); }
