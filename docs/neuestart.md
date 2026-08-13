# Falls der Dienst nicht startet

systemctl status hausautomation

sudo systemctl start hausautomation

journalctl -u hausautomation -n 30 --no-pager


#Zwei Commits, push, ausrollen (fetch + reset --hard + nixos-rebuild switch)

sudo git -C /var/src/hausautomation fetch origin
sudo git -C /var/src/hausautomation reset --hard origin/master
sudo git -C /var/src/hausautomation log --oneline -1
sudo nixos-rebuild switch