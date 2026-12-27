# Härdning av syshawk2

## Mål
Syshawk ska tåla att nås via reverse proxyn. Probe, server och dashboard behålls.

## Inte med nu
Larm, egna dashboardkonton, övervakning av servern själv och backup.

## Vägval
- **Härda tvåan (valt):** minst arbete, upplägget fungerar redan.
- **Skriva om som trea:** renare start, men allt måste byggas igen.
- **Behålla terminalen bakom lås:** bekvämt, men en kapad dashboard kan fortfarande ge skal. Bortvalt.

## Ändringar
1. **Ta bort terminalen:** kontrollkanalen och PTY i proben, terminalrutterna i servern, terminalkomponenten och xterm i dashboarden, beroenden, `shell`-inställningen och README-texten. Token skickas därmed inte längre i någon URL.
2. **Origin:** ny inställning `DASHBOARD_ORIGIN`. CORS och `/api/ws` släpper bara in den. Saknas den startar inte servern.
3. **Inloggning:** högst 5 misslyckade försök per användarnamn och per IP på 15 minuter, sedan 429. Klientens IP läses från proxyn, inte från en header som klienten själv kan sätta. Misslyckade försök loggas utan lösenord.
4. **Cookie:** sätt `Secure`. Inloggning kräver då HTTPS (localhost undantaget i de flesta webbläsare).
5. **Portar:** bindadressen för 8088 och 3030 blir en inställning med `127.0.0.1` som standard. Kontrollera vid driftsättning att proxyn och proberna fortfarande når fram.
6. **Tester och CI:** tester för punkt 2-4, och bygge plus tester i GitHub Actions.

## Uppgradering
Servern och dashboarden uppdateras först. Metrics från gamla prober fungerar som förut. Uppdatera sedan proberna så att terminalkoden försvinner från maskinerna. Har `shawk`-användaren fått sudo-rättigheter för terminalens skull ska de tas bort.

## Kvar att göra senare
Servern läser fortfarande värdens `/etc/shadow`. Egna konton vore nästa steg.
