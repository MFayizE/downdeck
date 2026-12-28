## ADDED Requirements

### Requirement: Downloads Go On After the VPN Is Back
When the bound interface is there again, the daemon SHALL continue the downloads that the kill switch has paused. A download that the user has paused MUST stay `Paused`. While the interface is gone, no waiting download MUST start or fail because of it.

#### Scenario: A short break of the VPN
- **WHEN** the VPN breaks during two downloads and one of them is paused by the user before it is back
- **THEN** the other one goes on by itself, and this one stays `Paused`
