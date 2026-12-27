CREATE TABLE Wmi (Id INTEGER, Wmi TEXT, ManufacturerId INTEGER);
INSERT INTO Wmi VALUES (1,'ABC',5);
CREATE TABLE Wmi_Make (WmiId INTEGER, MakeId INTEGER);
INSERT INTO Wmi_Make VALUES (1,9);
CREATE TABLE Wmi_VinSchema (WmiId INTEGER, VinSchemaId INTEGER, OrgId INTEGER, YearFrom INTEGER, YearTo INTEGER);
INSERT INTO Wmi_VinSchema VALUES (1,10,1,1990,2000);

CREATE TABLE Pattern (Id INTEGER PRIMARY KEY, VinSchemaId INTEGER, Keys TEXT, ElementId INTEGER, AttributeId TEXT);
INSERT INTO Pattern (VinSchemaId,Keys,ElementId,AttributeId) VALUES
(10,'12345',28,'100'), (10,'12345',5,'10'), (10,'12345',38,'Edition'),
(10,'12345',25,'20'), (10,'12345',18,'E5'), (10,'12345',146,'Motors'),
(10,'12345',9,'4'), (10,'12345',13,'1.6'), (10,'12345',24,'30'),
(10,'12345',67,'40'), (10,'12345',15,'50'), (10,'12345',42,'60'),
(10,'12345',65,'70'), (10,'12345',107,'80'), (10,'12345',55,'81'),
(10,'12345',69,'90'), (10,'12345',75,'101'), (10,'12345',77,'Region'),
(10,'12345',31,'City');

CREATE TABLE Manufacturer (Id INTEGER, Name TEXT);
INSERT INTO Manufacturer VALUES (5,'Factory');
CREATE TABLE Make (Id INTEGER, Name TEXT);
INSERT INTO Make VALUES (9,'Maker');
CREATE TABLE Model (Id INTEGER, Name TEXT);
INSERT INTO Model VALUES (100,'Small');
CREATE TABLE BodyStyle (Id INTEGER, Name TEXT);
INSERT INTO BodyStyle VALUES (10,'Estate');
CREATE TABLE GrossVehicleWeightRating (Id INTEGER, Name TEXT);
INSERT INTO GrossVehicleWeightRating VALUES (20,'Light');
CREATE TABLE FuelType (Id INTEGER, Name TEXT);
INSERT INTO FuelType VALUES (30,'Petrol');
CREATE TABLE FuelDeliveryType (Id INTEGER, Name TEXT);
INSERT INTO FuelDeliveryType VALUES (40,'Injection');
CREATE TABLE DriveType (Id INTEGER, Name TEXT);
INSERT INTO DriveType VALUES (50,'Front');
CREATE TABLE BrakeSystem (Id INTEGER, Name TEXT);
INSERT INTO BrakeSystem VALUES (60,'Hydraulic');
CREATE TABLE AirBagLocFront (Id INTEGER, Name TEXT);
INSERT INTO AirBagLocFront VALUES (70,'Driver');
CREATE TABLE AirBagLocations (Id INTEGER, Name TEXT);
INSERT INTO AirBagLocations VALUES (80,'Row one'), (81,'Row two');
CREATE TABLE AirBagLocKnee (Id INTEGER, Name TEXT);
INSERT INTO AirBagLocKnee VALUES (90,'Both');
CREATE TABLE Country (Id INTEGER, Name TEXT);
INSERT INTO Country VALUES (101,'Country');

CREATE TABLE VehicleSpecSchema (Id INTEGER, MakeId INTEGER);
INSERT INTO VehicleSpecSchema VALUES (2,9);
CREATE TABLE VehicleSpecSchema_Model (VehicleSpecSchemaId INTEGER, ModelId INTEGER);
INSERT INTO VehicleSpecSchema_Model VALUES (2,100);
CREATE TABLE VSpecSchemaPattern (Id INTEGER, SchemaId INTEGER);
INSERT INTO VSpecSchemaPattern VALUES (3,2);
CREATE TABLE VehicleSpecPattern (Id INTEGER PRIMARY KEY, VSpecSchemaPatternId INTEGER, IsKey INTEGER, ElementId INTEGER, AttributeId TEXT);
INSERT INTO VehicleSpecPattern (VSpecSchemaPatternId,IsKey,ElementId,AttributeId) VALUES
(3,1,38,'Edition'), (3,0,33,'5'), (3,0,61,'2'), (3,0,136,'12000.50'),
(3,0,37,'1'), (3,0,63,'6'), (3,0,36,'2'), (3,0,41,'3'), (3,0,119,'15'),
(3,0,120,'16'), (3,0,139,'91'), (3,0,86,'3'), (3,0,100,'4'), (3,0,170,'5'),
(3,0,174,'6'), (3,0,104,'7'), (3,0,177,'8'), (3,0,179,'9'), (3,0,172,'10'),
(3,0,176,'11');
CREATE TABLE Equipment (Id INTEGER, Name TEXT);
INSERT INTO Equipment VALUES
(1,'Manual'), (2,'Left'), (3,'ABS'), (4,'Traction'), (5,'DBS'), (6,'ACN'),
(7,'Camera'), (8,'DRL'), (9,'Lights'), (10,'Windows'), (11,'Keyless');
CREATE TABLE Element (Id INTEGER, LookupTable TEXT);
INSERT INTO Element SELECT ElementId, 'Equipment' FROM VehicleSpecPattern WHERE IsKey=0;
